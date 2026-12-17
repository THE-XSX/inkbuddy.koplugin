use crate::gif_stage::{self, GIF_DIR};
use crate::weather;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

pub const PHONE_PORT: u16 = 18080;
const MAX_GIF_BYTES: usize = 12 * 1024 * 1024;
const MAX_REQUEST_BYTES: usize = 14 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub enum PhoneAction {
    GifSelected { name: String },
    ReminderAdded { label: String, text: String },
    Notice,
}

struct SharedState {
    url: String,
    actions: Mutex<Vec<PhoneAction>>,
    status: Mutex<String>,
    running: AtomicBool,
}

static SHARED: OnceLock<Arc<SharedState>> = OnceLock::new();

fn local_ip() -> Option<IpAddr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect performs route selection without sending packets.
    sock.connect("8.8.8.8:80").ok()?;
    sock.local_addr().ok().map(|a| a.ip())
}

pub fn base_url() -> String {
    if let Some(state) = SHARED.get() {
        return state.url.clone();
    }
    let ip = if cfg!(test) {
        Some("192.168.1.141".to_string())
    } else {
        local_ip().map(|ip| ip.to_string())
    };
    match ip {
        Some(ip) => format!("http://{}:{}/", ip, PHONE_PORT),
        None => format!("http://192.168.1.141:{}/", PHONE_PORT),
    }
}

pub fn is_running() -> bool {
    SHARED
        .get()
        .map(|s| s.running.load(Ordering::Relaxed))
        .unwrap_or(false)
}

pub fn start() -> String {
    if let Some(state) = SHARED.get() {
        return state.url.clone();
    }
    gif_stage::ensure_gif_dir();
    let url = base_url();
    let state = Arc::new(SharedState {
        url: url.clone(),
        actions: Mutex::new(Vec::new()),
        status: Mutex::new("等待手机连接…".to_string()),
        running: AtomicBool::new(false),
    });
    let _ = SHARED.set(state.clone());
    match TcpListener::bind(("0.0.0.0", PHONE_PORT)) {
        Ok(listener) => {
            state.running.store(true, Ordering::Relaxed);
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if let Ok(stream) = stream {
                        let st = state.clone();
                        let _ = handle_connection(stream, &st);
                    }
                }
            });
        }
        Err(e) => {
            if let Ok(mut s) = state.status.lock() {
                *s = format!("服务启动失败：{}", e);
            }
        }
    }
    url
}

pub fn take_actions() -> Vec<PhoneAction> {
    if let Some(state) = SHARED.get() {
        if let Ok(mut a) = state.actions.lock() {
            return std::mem::take(&mut *a);
        }
    }
    Vec::new()
}

pub fn status_text() -> String {
    if let Some(state) = SHARED.get() {
        if let Ok(s) = state.status.lock() {
            return s.clone();
        }
    }
    "等待手机连接…".to_string()
}

fn set_status(state: &SharedState, msg: impl Into<String>, notify: bool) {
    if let Ok(mut s) = state.status.lock() {
        *s = msg.into();
    }
    if notify {
        if let Ok(mut a) = state.actions.lock() {
            a.push(PhoneAction::Notice);
        }
    }
}

fn push_action(state: &SharedState, action: PhoneAction) {
    if let Ok(mut a) = state.actions.lock() {
        a.push(action);
    }
}

struct HttpRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn find_subslice(hay: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    if needle.is_empty() || start >= hay.len() {
        return None;
    }
    hay[start..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + start)
}

fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("连接已关闭".to_string());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n", 0) {
            header_end = pos;
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err("请求头过大".to_string());
        }
    }
    let header_text = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = header_text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let content_length = headers
        .get("content-length")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_REQUEST_BYTES {
        return Err("请求内容过大".to_string());
    }
    if headers
        .get("expect")
        .map(|v| v.to_ascii_lowercase().contains("100-continue"))
        .unwrap_or(false)
    {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        let _ = stream.flush();
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut tmp).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_length);
    Ok(HttpRequest {
        method,
        target,
        headers,
        body,
    })
}

fn handle_connection(mut stream: TcpStream, state: &Arc<SharedState>) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let req = match read_request(&mut stream) {
        Ok(r) => r,
        Err(_) => return Ok(()),
    };
    let (path, _query) = req.target.split_once('?').unwrap_or((&req.target, ""));
    match (req.method.as_str(), path) {
        ("GET", "/") => {
            set_status(state, "手机已打开上传页面", true);
            respond_html(&mut stream, 200, &render_home())
        }
        ("GET", "/favicon.ico") => {
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            Ok(())
        }
        ("POST", "/upload-gif") => {
            match extract_uploaded_gif(&req) {
                Ok((name, size)) => {
                    push_action(state, PhoneAction::GifSelected { name: name.clone() });
                    set_status(state, format!("已上传并选中 GIF：{}（{} KB）", name, (size + 1023) / 1024), false);
                    let msg = format!("已上传 GIF：{}", name);
                    respond_html(
                        &mut stream,
                        200,
                        &render_result(&msg, "已自动设为当前 GIF，回到 Kobo 点「保存返回」后即可看到。"),
                    )
                }
                Err(e) => {
                    set_status(state, format!("GIF 上传失败：{}", e), true);
                    respond_html(&mut stream, 400, &render_result("上传失败", &e))
                }
            }
        }
        ("POST", "/select-gif") => {
            let form = parse_form(&req.body);
            let name = form.get("name").cloned().unwrap_or_default().trim().to_string();
            if name.is_empty()
                || !name.to_ascii_lowercase().ends_with(".gif")
                || name.contains('/')
                || name.contains('\\')
                || !Path::new(GIF_DIR).join(&name).is_file()
            {
                set_status(state, "选择的 GIF 不存在", true);
                respond_html(&mut stream, 400, &render_result("选择失败", "文件不存在或不是有效的 GIF。"))
            } else {
                push_action(state, PhoneAction::GifSelected { name: name.clone() });
                set_status(state, format!("已选择 GIF：{}", name), false);
                respond_html(
                    &mut stream,
                    200,
                    &render_result(&format!("已选择：{}", name), "回到 Kobo 点「保存返回」后生效。"),
                )
            }
        }
        ("POST", "/add-reminder") => {
            let form = parse_form(&req.body);
            let label_raw = form.get("label").cloned().unwrap_or_default();
            let text_raw = form.get("text").cloned().unwrap_or_default();
            let label: String = label_raw
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(24)
                .collect();
            if label.is_empty() {
                set_status(state, "提醒标题不能为空", true);
                respond_html(&mut stream, 400, &render_result("添加失败", "提醒标题不能为空。"))
            } else {
                let text: String = {
                    let desc: String = text_raw.trim().chars().take(80).collect();
                    if desc.is_empty() {
                        format!("{}！打工人劳逸结合", label)
                    } else {
                        desc
                    }
                };
                push_action(state, PhoneAction::ReminderAdded { label: label.clone(), text: text.clone() });
                set_status(state, format!("已添加提醒：{}", label), false);
                respond_html(
                    &mut stream,
                    200,
                    &render_result(&format!("已添加提醒：{}", label), "回到 Kobo 点「保存返回」后生效。"),
                )
            }
        }
        _ => respond_html(&mut stream, 404, &render_result("404", "页面不存在")),
    }
}

fn respond_html(stream: &mut TcpStream, status: u16, html: &str) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Error",
    };
    let body = html.as_bytes();
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        reason,
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn parse_form(body: &[u8]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let s = String::from_utf8_lossy(body);
    for pair in s.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(k), percent_decode(v));
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn extract_filename(part_headers: &str) -> Option<String> {
    for line in part_headers.split("\r\n") {
        if line.to_ascii_lowercase().starts_with("content-disposition:") {
            if let Some(pos) = line.find("filename=\"") {
                let rest = &line[pos + 10..];
                if let Some(end) = rest.find('"') {
                    return Some(rest[..end].to_string());
                }
            }
        }
    }
    None
}

fn sanitize_gif_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let mut name: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '<' && *c != '>' && *c != ':')
        .collect();
    if !name.to_ascii_lowercase().ends_with(".gif") {
        name.push_str(".gif");
    }
    if name.chars().count() > 60 {
        let stem: String = name.chars().take(56).collect();
        name = format!("{}.gif", stem.trim_end_matches('.'));
    }
    if name.is_empty() || name.eq_ignore_ascii_case(".gif") {
        name = "upload.gif".to_string();
    }
    name
}

fn extract_uploaded_gif(req: &HttpRequest) -> Result<(String, usize), String> {
    let ct = req
        .headers
        .get("content-type")
        .ok_or_else(|| "缺少 Content-Type".to_string())?;
    if !ct.to_ascii_lowercase().starts_with("multipart/form-data") {
        return Err("上传格式不正确".to_string());
    }
    let boundary = ct
        .split(';')
        .find_map(|p| {
            let p = p.trim();
            p.strip_prefix("boundary=").map(|b| b.trim_matches('"').to_string())
        })
        .ok_or_else(|| "缺少 multipart boundary".to_string())?;
    if boundary.is_empty() {
        return Err("缺少 multipart boundary".to_string());
    }
    let delim = format!("--{}", boundary).into_bytes();
    let body = &req.body;
    let mut pos = 0usize;
    while let Some(idx) = find_subslice(body, &delim, pos) {
        let mut part_start = idx + delim.len();
        if body[part_start..].starts_with(b"--") {
            break;
        }
        if body[part_start..].starts_with(b"\r\n") {
            part_start += 2;
        }
        let next = match find_subslice(body, &delim, part_start) {
            Some(p) => p,
            None => break,
        };
        let mut part_end = next;
        if part_end >= part_start + 2 && &body[part_end - 2..part_end] == b"\r\n" {
            part_end -= 2;
        }
        let part = &body[part_start..part_end];
        if let Some(hdr_end) = find_subslice(part, b"\r\n\r\n", 0) {
            let hdrs = String::from_utf8_lossy(&part[..hdr_end]).to_string();
            if let Some(raw_name) = extract_filename(&hdrs) {
                let content = &part[hdr_end + 4..];
                if content.is_empty() {
                    return Err("文件内容为空".to_string());
                }
                if content.len() > MAX_GIF_BYTES {
                    return Err("GIF 文件超过 12 MB 上限".to_string());
                }
                if !(content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a")) {
                    return Err("不是有效的 GIF 文件".to_string());
                }
                let name = sanitize_gif_name(&raw_name);
                gif_stage::ensure_gif_dir();
                let path = Path::new(GIF_DIR).join(&name);
                fs::write(&path, content).map_err(|e| format!("保存失败：{}", e))?;
                // Best-effort: validate that InkBuddy can decode the uploaded GIF.
                if let Err(e) = gif_stage::GifPlayer::load_file(&path) {
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                return Ok((name, content.len()));
            }
        }
        pos = next;
    }
    Err("没有找到上传的 GIF 文件".to_string())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const PAGE_CSS: &str = r#"
  *{box-sizing:border-box}
  body{margin:0;background:#f7f7f5;color:#0a0a0a;font-family:"Noto Sans SC","PingFang SC","Microsoft YaHei",system-ui,sans-serif;-webkit-font-smoothing:antialiased}
  .wrap{max-width:560px;margin:0 auto;padding:24px 16px 48px}
  header{padding-bottom:16px;border-bottom:2px solid #0a0a0a;margin-bottom:18px}
  h1{margin:0;font-size:26px;letter-spacing:-.02em}
  .sub{color:#666;font-size:13px;line-height:1.65;margin:8px 0 0}
  section{background:#fff;border:1px solid #d9d9d5;border-radius:16px;padding:16px;margin-bottom:14px}
  h2{margin:0 0 12px;font-size:18px}
  h3{margin:16px 0 8px;font-size:13px;color:#666;font-weight:700}
  label{display:block;font-size:13px;color:#333;margin:10px 0 6px;font-weight:600}
  input[type=text],input[type=file]{width:100%;font-size:16px;padding:12px;border:1px solid #cfcfca;border-radius:10px;background:#fff;color:#111}
  input[type=text]:focus{outline:2px solid #0a0a0a;border-color:#0a0a0a}
  button{width:100%;margin-top:12px;font-size:15px;font-weight:700;padding:12px 14px;border-radius:10px;border:1px solid #0a0a0a;background:#0a0a0a;color:#fff;cursor:pointer}
  button.ghost{background:#fff;color:#0a0a0a;border-color:#cfcfca;font-weight:600}
  button.ghost.current{border-color:#0a0a0a;background:#0a0a0a;color:#fff}
  .row{margin-bottom:8px}
  .row button{display:flex;justify-content:space-between;align-items:center;text-align:left;margin-top:0;font-weight:600;font-size:14px;padding:12px 14px}
  .row button span{font-size:12px;opacity:.65;font-weight:500}
  .muted{color:#777;font-size:13px;margin:6px 0 0}
  .result{text-align:center;padding:34px 10px 10px}
  .result h1{font-size:24px;margin-bottom:10px}
  .result p{color:#555;font-size:14px;line-height:1.7;margin:0 0 18px}
  a.btn{display:inline-block;text-decoration:none;background:#0a0a0a;color:#fff;border-radius:10px;padding:12px 20px;font-weight:700;font-size:15px}
  footer{color:#888;font-size:12px;text-align:center;margin-top:20px}
"#;

fn render_home() -> String {
    let cfg = weather::read_config();
    let current = cfg.work_mode.gif_path.clone();
    let files = gif_stage::list_gif_files();
    let mut gif_rows = String::new();
    for f in &files {
        let name = html_escape(&f.name);
        let size = if f.size_bytes >= 1024 * 1024 {
            format!("{:.2} MB", f.size_bytes as f64 / 1048576.0)
        } else {
            format!("{:.0} KB", f.size_bytes as f64 / 1024.0)
        };
        let is_current = !current.is_empty() && current == f.name;
        let cls = if is_current { "ghost current" } else { "ghost" };
        let tag = if is_current { "使用中" } else { "点击使用" };
        gif_rows.push_str(&format!(
            r#"<form class="row" method="post" action="/select-gif"><input type="hidden" name="name" value="{}"><button class="{}" type="submit">{}<span>{} · {}</span></button></form>"#,
            name, cls, name, size, tag
        ));
    }
    if gif_rows.is_empty() {
        gif_rows = r#"<p class="muted">还没有 GIF 文件，先从上方上传一个吧。</p>"#.to_string();
    }
    let mut custom_rows = String::new();
    for r in cfg.work_mode.reminders.iter() {
        if matches!(r.kind, crate::work_mode::ReminderKind::Custom) {
            let label = html_escape(&r.label);
            let text = html_escape(&r.text);
            custom_rows.push_str(&format!(
                "<p class=\"muted\"><b>{}</b> · {}</p>",
                label, text
            ));
        }
    }
    if custom_rows.is_empty() {
        custom_rows = r#"<p class="muted">还没有自定义提醒。</p>"#.to_string();
    }
    format!(
        r#"<!DOCTYPE html><html lang="zh-CN"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>InkBuddy 手机传输</title><style>{}</style></head><body><div class="wrap">
<header><h1>InkBuddy 手机传输</h1><p class="sub">手机与 Kobo 连接同一 Wi-Fi 后使用。上传的 GIF 和输入的中文提醒会同步到设备，回到 Kobo 点「保存返回」即可生效。</p></header>
<section><h2>GIF 动图</h2>
<form method="post" action="/upload-gif" enctype="multipart/form-data">
<label for="gif">选择一个 .gif 文件（最大 12 MB）</label>
<input id="gif" type="file" name="gif" accept="image/gif,.gif" required>
<button type="submit">上传 GIF 并设为当前</button>
</form>
<h3>设备里的 GIF</h3>
{}
</section>
<section><h2>自定义提醒</h2>
<form method="post" action="/add-reminder">
<label for="label">提醒标题（必填，显示为大标题）</label>
<input id="label" type="text" name="label" maxlength="24" required placeholder="例如：起来喝水">
<label for="text">提醒说明（可选）</label>
<input id="text" type="text" name="text" maxlength="80" placeholder="例如：补充 200ml 温水，顺便活动一下">
<button type="submit">添加到 Kobo 提醒列表</button>
</form>
<h3>当前自定义提醒</h3>
{}
</section>
<footer>InkBuddy · 局域网传输</footer>
</div></body></html>"#,
        PAGE_CSS, gif_rows, custom_rows
    )
}

fn render_result(title: &str, message: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html lang="zh-CN"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{}</title><style>{}</style></head><body><div class="wrap"><div class="result"><h1>{}</h1><p>{}</p><a class="btn" href="/">返回继续</a></div></div></body></html>"#,
        html_escape(title),
        PAGE_CSS,
        html_escape(title),
        html_escape(message)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_percent_decode_utf8_and_gif_name() {
        assert_eq!(percent_decode("%E8%B5%B7%E6%9D%A5%E5%96%9D%E6%B0%B4"), "起来喝水");
        assert_eq!(percent_decode("hello+world"), "hello world");
        assert_eq!(sanitize_gif_name(r"C:\fakepath\mario.gif"), "mario.gif");
        assert_eq!(sanitize_gif_name("test"), "test.gif");
        assert_eq!(sanitize_gif_name(""), "upload.gif");
    }

    #[test]
    fn test_parse_form_fields() {
        let f = parse_form(b"label=%E5%96%9D%E6%B0%B4&text=%E8%A1%A5%E5%85%85200ml");
        assert_eq!(f.get("label").map(|s| s.as_str()), Some("喝水"));
        assert_eq!(f.get("text").map(|s| s.as_str()), Some("补充200ml"));
    }
}
