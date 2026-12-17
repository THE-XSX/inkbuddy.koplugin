# InkBuddy · 墨捏牛

**InkBuddy（墨捏牛）** 是一个专为 **Kobo 墨水屏阅读器** 打造的纯 Rust 桌面天气看板与桌面时钟伴侣应用（以 `758×1024` 为逻辑布局基准，运行时自动检测屏幕分辨率并直出渲染，兼容 Kobo Nia `758×1024` 与 Kobo Libra Colour `1264×1680`）。

应用直接渲染灰度位图并写入 Linux Framebuffer（`/dev/fb0`），结合 `fbink` 实现针对 E-Ink 屏幕优化的局部刷新与全刷去残影体验，同时内置可触控的城市切换、桌面时钟以及简洁的「牛马模式」（下班倒计时、实时日薪估算、可自定义 GIF 动图区域与健康提醒）。

---

## 在线宣传片 & 交互体验

点击下方链接即可在浏览器中直接打开 **InkBuddy 交互宣传片 & 真实比例 Kobo 模拟器**（支持自动播放 6 幕宣传片，也可直接点击屏幕内的木鱼、宠物切换、QWERTY 键盘与健康打卡圆点）：

- 🌐 **网页在线交互（即点即开）**：[点击进入 InkBuddy 交互宣传片](https://htmlpreview.github.io/?https://github.com/THE-XSX/inkbuddy.koplugin/blob/main/docs/index.html)
- 📦 **KOReader 插件直装包下载**：[国内加速下载 inkbuddy.koplugin.zip](https://gh-proxy.com/https://github.com/THE-XSX/inkbuddy.koplugin/releases/latest/download/inkbuddy.koplugin.zip) / [GitHub Releases](https://github.com/THE-XSX/inkbuddy.koplugin/releases/latest/download/inkbuddy.koplugin.zip)

---

## 界面示意图

以下截图均为项目内置渲染引擎在 `758×1024` 逻辑分辨率下的预览输出（实机会按检测到的屏幕分辨率直接栅格化）：

| 今日天气看板 | 墨捏牛 · 下班倒计时 + GIF 动图 | 实时薪资主角视图 |
| :---: | :---: | :---: |
| <img src="docs/images/1_dashboard.png" width="230" alt="天气看板" /> | <img src="docs/images/8_clock_work_gif.png" width="230" alt="牛马模式倒计时" /> | <img src="docs/images/14_v2_salary_hero.png" width="230" alt="实时薪资主角" /> |
| **GIF 动图区域 · 上传引导** | **暗语防社死健康提醒** | **准点下班庆祝战报** |
| <img src="docs/images/9_clock_work_gif_empty.png" width="230" alt="GIF 动图区域" /> | <img src="docs/images/16_v2_fullscreen_kegel_stealth.png" width="230" alt="暗语健康提醒" /> | <img src="docs/images/17_v2_offwork_celebrate.png" width="230" alt="下班庆祝界面" /> |

<details>
<summary>查看更多界面（城市搜索、GIF 动图设置、牛马设置面板）</summary>

| 城市检索（QWERTY 键盘） | GIF 动图设置 | 牛马模式设置面板 |
| :---: | :---: | :---: |
| <img src="docs/images/4_edit_search.png" width="230" alt="城市搜索" /> | <img src="docs/images/11_work_settings_gif.png" width="230" alt="GIF 设置" /> | <img src="docs/images/10_work_settings_schedule.png" width="230" alt="牛马设置" /> |

</details>

---

## 功能特性

- **墨水屏天气看板**
  - 实时气温、体感温度、湿度、风速、紫外线指数、降水概率、日出/日落时间
  - 未来 24 小时温度/降水趋势图与 5 日天气预报
  - 顶部状态栏显示设备电量（读取 `/sys/class/power_supply`）、当前日期、定位模式与更新时间
  - 支持定时自动刷新（默认 30 分钟）与底部按钮手动刷新
- **多方式定位与城市搜索**
  - 支持 **IP 自动定位**（优先 `api.ip.sb`，备选 `ipwho.is`、`ip-api.com`）与 **手动指定城市**
  - 内置 20 个热门城市快捷选择，内置中国省市县拼音/中文检索表（[src/china_cities.tsv](src/china_cities.tsv)），并支持通过 Open-Meteo Geocoding API 搜索全球城市
  - 提供墨水屏触控 QWERTY 虚拟键盘用于搜索输入
- **桌面时钟 & 「牛马模式」**
  - 大字号时间与日期展示，并保留关键天气摘要
  - **Hero 主视图切换**：支持在「下班倒计时 / 进度条」与「今日已赚实时日薪」之间点击切换
  - **自定义 GIF 动图区域**：把 `.gif` 放进 `/mnt/onboard/.adds/alpine/gifs/`，在「牛马设置 → GIF 动图」中刷新并选择，或直接用手机扫码上传；自动处理透明与帧处置，转换为高对比 1-bit 黑白帧，按设备局刷上限重采样播放（Kobo Nia 实测 A2 局刷约 5 fps，其余设备保守 4 fps），每 60 帧自动 GC16 清残影；轻点 GIF 可暂停/继续，无 GIF 时轻点进入 GIF 设置
  - **手机扫码传输**：运行期间在局域网启动轻量 HTTP 服务（端口 `18080`），「牛马设置 → 手机传输」页显示二维码与地址；手机连接同一 Wi-Fi 扫码即可上传 GIF（自动选中）或输入中文标题/说明添加自定义提醒，无需在墨水屏上使用英文键盘
  - **健康与下班提醒**：支持提肛、起来走走、喝水、下班倒计时、护眼远眺及自定义提醒；后台自动触发，主界面不再保留点击触发入口；支持横幅叠加显示或全屏提醒（含「伪装成阅读界面」的摸鱼防窥模式，以及必点确认选项）
  - **独立设置面板**：可在设备上通过触控直接配置上下班时间、工作日、月薪、GIF 动图、手机传输与提醒策略
- **E-Ink 专属渲染与安全退出**
  - 使用 `tiny-skia` + `ab_glyph` 纯 Rust 软渲染，高对比灰度配色与字体覆盖增强
  - 利用 `fbink` 的区域刷新（`GC16` / `DU`）减少全屏闪烁
  - 支持点击「返回阅读」或按下设备电源键退出：在 KOReader 内可无缝回到书页；在原生 Nickel 下通过 [inkbuddy.sh](packaging/koboroot/inkbuddy.sh) 清理 Wi-Fi 并恢复 Nickel 阅读系统

---

## 目录结构

```text
.
├── Cargo.toml                 # Rust 依赖与体积优化发布配置
├── Cargo.lock                 # 锁定依赖版本
├── build.rs                   # 编译期嵌入 assets/pets/ 桌宠矢量资产
├── ui_preview.html            # 早期浏览器端 UI 布局与视觉调优预览页
├── work_ui_preview.html       # 牛马界面重构与 GIF 上传交互预览页
├── src/                       # Rust 核心源码
│   ├── main.rs                # 主事件循环、界面状态机与 CLI 工具入口
│   ├── gif_stage.rs           # GIF 解码、设备帧率上限、1-bit 黑白转换与帧重采样
│   ├── phone_server.rs        # 局域网手机上传/输入服务（二维码页、GIF 上传、中文提醒）
│   ├── pets.rs                # 旧版桌宠矢量路径（预留/兼容）
│   ├── weather.rs             # 天气/定位 API 请求、配置持久化与本地城市检索
│   ├── render.rs              # 天气看板、城市编辑页与时钟界面渲染 + Framebuffer/FBInk 输出
│   ├── input.rs               # Linux evdev 触控与电源键事件监听（动态休眠）
│   ├── work_mode.rs           # 牛马模式业务逻辑、日薪计算、木鱼与提醒状态机
│   ├── work_ui.rs             # 牛马模式时钟、全屏提醒与三标签设置界面渲染及命中测试
│   └── china_cities.tsv       # 内置中国城市与区县坐标索引数据
├── assets/
│   └── pets/                  # 独立桌宠矢量资产（manifest.json 与各宠物 JSON）
├── packaging/                 # 发行打包模板（KOReader 与 KoboRoot 分离维护）
│   ├── koreader/
│   │   └── inkbuddy.koplugin/ # KOReader 插件源码（_meta.lua、main.lua）
│   └── koboroot/              # 原生 KoboRoot 一键包模板
│       ├── inkbuddy.sh        # 启动与退出恢复脚本（暂停/重启 Nickel）
│       └── nm/inkbuddy        # NickelMenu 菜单入口配置
├── scripts/
│   ├── sync_pets.py           # 同步 assets/pets/ 到网页端 docs/pets.js
│   └── package_release.py     # 一键打包 outputs/inkbuddy.koplugin.zip 与 outputs/KoboRoot.tgz
├── docs/                      # 交互式宣传片 & GitHub Pages（index.html、pets.js、images/）
└── outputs/                   # 本地打包输出目录（.gitignore 忽略，含两个发行压缩包）
```

---

## 依赖与运行前提（Kobo 设备端）

1. **已安装 KOReader**（默认路径 `/mnt/onboard/.adds/koreader`），本程序会调用以下组件：
   - `fbink`：`/mnt/onboard/.adds/koreader/fbink`
   - 必备中文字体：`/mnt/onboard/.adds/koreader/fonts/noto/NotoSansCJKsc-Regular.otf`
   - 可选字体（存在时自动启用）：
     - `NotoSansCJKsc-Bold.otf` 或 `NotoSansCJKsc-Medium.otf`
     - `NotoSans-Bold.ttf`
     - `/mnt/onboard/.adds/koreader/fonts/droid/DroidSansMono.ttf`
2. **已连接 Wi-Fi**（天气和 IP 定位需要网络；断网时会自动回退读取本地缓存）。
3. **屏幕参数**：运行时自动读取 `/dev/fb0` 获取实际分辨率、色深与行宽，并适配触控方向；界面保持 `758×1024` 逻辑布局，按实际分辨率直接栅格化输出，局部刷新矩形自动换算为物理坐标。支持 Kobo Nia（`758×1024` 8bpp）与 Kobo Libra Colour（`1264×1680` 32bpp RGBA）。

---

## 编译指南

### 交叉编译至 Kobo（ARMv7 musl）

项目面向 32 位 ARM Linux 静态链接（无 glibc 依赖），目标三元组为 `armv7-unknown-linux-musleabihf`：

```bash
rustup target add armv7-unknown-linux-musleabihf
cargo build --release --target armv7-unknown-linux-musleabihf
```

> 若在 Windows / macOS 下交叉编译，需提前安装对应 ARMv7 Linux musl 交叉链接器（如 `arm-linux-gnueabihf-gcc` 或 `zigbuild` / `cross`）并在 `.cargo/config.toml` 中配置 `linker`。

编译产物位于：

```text
target/armv7-unknown-linux-musleabihf/release/inkbuddy
```

`Cargo.toml` 中的 `[profile.release]` 已开启 `opt-level = "z"`、`lto = true`、`strip = true` 与 `panic = "abort"` 以控制二进制体积。

### 一键打包发行包

编译完成后运行打包脚本，即可在 `outputs/` 下同时生成 KOReader 插件包与原生 KoboRoot 包：

```bash
python scripts/package_release.py
# 产物：
#   outputs/inkbuddy.koplugin.zip
#   outputs/KoboRoot.tgz
```

---

## 安装与部署

提供两种完全独立的发行包，请按你的使用习惯任选其一：

| 发行包 | 适用场景 | 入口位置 | 是否需要重启 Kobo |
| --- | --- | --- | --- |
| **`inkbuddy.koplugin.zip`** | 已安装 KOReader，习惯阅读中切出看天气/敲木鱼 | KOReader「工具 → InkBuddy 墨捏牛」 | 仅重启 KOReader（免重启设备） |
| **`KoboRoot.tgz`** | 原生系统（Nickel）主界面直接打开 | NickelMenu「InkBuddy 墨捏牛」 | 需要（覆盖 `.kobo/` 后自动更新） |

### 方式一：KOReader 插件直装（`inkbuddy.koplugin.zip`，推荐）

无需 `KoboRoot.tgz`、无需 NickelMenu、也不用重启 Kobo（`inkbuddy.koplugin.zip` 已内置 `inkbuddy` 二进制）：

1. 下载 [inkbuddy.koplugin.zip（国内加速）](https://gh-proxy.com/https://github.com/THE-XSX/inkbuddy.koplugin/releases/latest/download/inkbuddy.koplugin.zip)（或从 [GitHub Releases](https://github.com/THE-XSX/inkbuddy.koplugin/releases/latest/download/inkbuddy.koplugin.zip) 下载），直接解压到设备 `.adds/koreader/plugins/`，确保目录结构为：
   ```text
   .adds/koreader/plugins/inkbuddy.koplugin/
   ├── _meta.lua
   ├── main.lua
   └── bin/
       └── inkbuddy
   ```
2. 重启 KOReader 后，在顶部菜单「**工具 → InkBuddy 墨捏牛**」即可一键打开，点击「返回阅读」或按电源键即可无缝回到当前书页（不会断开 KOReader 的 Wi-Fi）。

### 方式二：使用 `KoboRoot.tgz` 一键安装（原生 NickelMenu 入口）

1. 确保设备已安装 **KOReader** 与 **NickelMenu**。
2. 从 [GitHub Releases](https://github.com/THE-XSX/inkbuddy.koplugin/releases/latest/download/KoboRoot.tgz)（或[国内加速下载](https://gh-proxy.com/https://github.com/THE-XSX/inkbuddy.koplugin/releases/latest/download/KoboRoot.tgz)）下载 `KoboRoot.tgz`（**不要在电脑上解压**）。
3. 将 Kobo 通过 USB 连接电脑，把 `KoboRoot.tgz` 放入设备根目录下的隐藏文件夹 `.kobo/` 中（即 `.kobo/KoboRoot.tgz`）。
4. 安全弹出并拔掉数据线，Kobo 会自动重启完成安装，并在主界面 NickelMenu 菜单中自动生成「`InkBuddy 墨捏牛`」入口（不会覆盖已有个人配置与统计数据）。

### 方式三：手动部署（NickelMenu）

1. 将编译好的二进制文件 `inkbuddy` 与启动脚本 [inkbuddy.sh](packaging/koboroot/inkbuddy.sh) 放入 Kobo 的：
   ```text
   /mnt/onboard/.adds/alpine/
   ```
   （确保 `inkbuddy.sh` 为 LF 换行并具有可执行权限 `chmod +x`。）
2. 通过 **NickelMenu** 或 SSH 启动 `inkbuddy.sh`。例如在 `.adds/nm/inkbuddy` 中添加：
   ```text
   menu_item :main :InkBuddy 墨捏牛 :cmd_spawn :quiet :/mnt/onboard/.adds/alpine/inkbuddy.sh
   ```
3. 启动后，脚本会自动接管环境并暂停 Nickel，将程序拷贝至 `/tmp/inkbuddy` 运行（避免占用 `/mnt/onboard` 影响 USB 挂载）；退出时自动清理 Wi-Fi 模块并恢复 Nickel。

### 设备端运行时文件

程序会在 `/mnt/onboard/.adds/alpine/` 下自动读写以下 JSON 文件：

- `gifs/`：自定义 GIF 上传目录（设备会在启动时自动创建，可通过 USB / SSH 放入 `.gif` 文件）
- `weather_config.json`：城市、刷新间隔与牛马模式配置（含当前选中的 GIF 文件名）
- `loc_cache.json`：定位结果缓存
- `weather_cache.json`：最近一次天气数据缓存
- `work_stats.json`：牛马模式每日统计数据（敲击次数、额外收益、健康打卡等）

---

## 本地开发、测试与调试

在开发机上运行单元测试：

```bash
cargo test
```

导出全部界面测试截图用于检查排版（在设置了环境变量 `KOBO_DUMP_DIR` 时，`test_render_ui_previews` 会自动导出各页面 PNG）：

```bash
# PowerShell
$env:KOBO_DUMP_DIR = "ui_shots"
cargo test test_render_ui_previews

# Bash
KOBO_DUMP_DIR=ui_shots cargo test test_render_ui_previews
```

此外，二进制本身也支持以下调试参数（需目标设备或字体路径存在）：

- `--once`：渲染一次天气看板后立即退出
- `--bench`：测量字体加载、TLS 初始化、定位、天气请求与渲染耗时
- `--dump-ui [输出目录]`：直接导出各主要界面 PNG（默认 `/tmp/ui_shots`）

也可以直接在浏览器中打开 [ui_preview.html](ui_preview.html) 预览各页面设计稿效果。

---

## 数据与服务致谢

- 天气预报与地理编码数据：[Open-Meteo](https://open-meteo.com/)
- IP 归属地定位服务：[ip.sb](https://api.ip.sb/)、[ipwho.is](https://ipwho.is/)、[ip-api.com](https://ip-api.com/)
- 墨水屏刷新工具与默认字体支持：[FBInk](https://github.com/NiLuJe/FBInk) / [KOReader](https://github.com/koreader/koreader)

---

## 开源协议

本项目基于 [GNU General Public License v3.0 (GPL-3.0)](LICENSE) 开源。
