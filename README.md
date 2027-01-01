Windows:<img width="1920" height="1080" alt="Windows" src="https://github.com/user-attachments/assets/44d83676-49d8-40dd-9979-d90e898d467e" />
ArchLinux-Niri:<img width="1920" height="1080" alt="2027-01-01_16-04-14" src="https://github.com/user-attachments/assets/00646e8a-0316-4676-b79c-a3e6e65d8067" />

# π Calculator — Windows 11 Fluent 2 (Tauri 2 + Rust)

[![English](https://img.shields.io/badge/English-0078D4?style=for-the-badge)](#english) [![中文](https://img.shields.io/badge/中文-2EA043?style=for-the-badge)](#中文)

---

<a id="english"></a>
## English

Rebuild the original egui version as a **Tauri 2 + Web frontend** Fluent-style desktop app, replacing the π algorithm from Spigot with the **Chudnovsky formula + binary splitting**, producing exact digits and orders-of-magnitude speed improvements. The app uses a transparent window with translucent Fluent surfaces; Windows uses native DWM backdrops, while Linux transparency/blur is provided by the desktop compositor.

The legacy egui implementation is fully preserved in `legacy-egui/`, and can still be built and run independently for comparison.

### Project Structure

```text
PR/
├── Cargo.toml                 # Workspace root (src-tauri + legacy-egui)
├── package.json               # @tauri-apps/cli, npm run dev / build
├── src-tauri/
│   ├── Cargo.toml             # tauri 2 + dashu 0.6.5 (fma-ntt)
│   ├── tauri.conf.json        # Opaque window, withGlobalTauri, frontendDist = ../web
│   ├── capabilities/default.json
│   ├── build.rs
│   ├── icons/                 # 32/128/128@2x PNG + icon.ico
│   └── src/
│       ├── main.rs            # Tauri commands, Windows DWM appearance, save-on-close
│       ├── pi.rs              # Chudnovsky binary splitting, worker thread, pause/reset/save
│       └── memory.rs          # GlobalMemoryStatusEx / /proc/meminfo memory detection
├── web/                       # Static frontend, no npm frontend build step required
│   ├── index.html             # Two pages: calculator / memory settings
│   ├── main.js                # IPC, state machine, navigation, Reveal, memory controls
│   ├── icons.js               # Custom Fluent/Segoe-style SVG icons
│   └── styles/
│       ├── tokens.css         # Fluent 2 color/radius/easing tokens, light/dark themes
│       ├── fluent.css         # NavigationView, cards, buttons, sliders, toggles, scrollbars
│       └── animations.css     # Reveal highlight, page transitions, press rebound
└── legacy-egui/               # Old egui/Spigot version (preserved)
```

### Features (identical to the legacy version)

- **Custom left NavigationView**: "Calculator" / "Memory Settings" (English UI by default, switchable to Chinese), icon + label; hamburger button expands/collapses the sidebar; the blue vertical selection indicator slides smoothly using `transform: translateY()` + `transition: 230ms cubic-bezier(0.2, 0, 0, 1)`.
- **Calculator page**: "Start Calculation" → "Pause" → "Resume"; pausing preserves the current arbitrary-precision state and result without restarting, and consumes no CPU while paused; "Reset to 0" saves the current result first, then releases calculation memory and stops the thread.
- **Auto-save**: Full decimal digits are saved as `pi_YYYYMMDD_HHMMSS_<digits>digits.txt` in the same directory as the executable (same-second name collisions automatically get `_1`, `_2`, etc.). Reaching the memory limit, low-memory conditions, or closing the window also triggers a save before exit.
- **Memory Settings**: Slider + keyboard-editable MB input on the left; defaults to 80% of physical memory (falls back to 4 GB if detection fails); reaching the limit auto-saves and stops; the "Unlimited" toggle disables the above settings and automatically saves a checkpoint and stops when available system memory is nearly exhausted.

### Visual and Animation Implementation

| Effect | Implementation | Native Fidelity |
| --- | --- | --- |
| Fluent background and cards | Translucent CSS surfaces; native Windows Mica/Acrylic where available | Desktop-compositor dependent |
| Auto light/dark theme | `prefers-color-scheme` real-time listener; Windows synchronizes the DWM title bar theme | Follows system |
| Window border and corners | Consistent content layout; DWM rounded corners on Windows; other systems follow desktop window decorations | Native window decoration |
| NavigationView sliding indicator | Single element `transform: translateY(...)` + `230ms cubic-bezier(0.2,0,0,1)` | High-fidelity WinUI 3 clone |
| Reveal hover highlight | `pointermove` updates `--mx/--my`, `radial-gradient` overlay, card 1px border glow clipped with mask | Approximate (not WinUI 3 compositor) |
| Press rebound / card transitions | `scale(0.98)` + `--ease-fluent`, card hover background/border/shadow transitions | High-fidelity clone |
| Page expand / collapse | `grid-template-columns` 220ms transition + label opacity fade + page crossfade | High-fidelity clone |
| Slider / Toggle / Scrollbar | Custom `::-webkit-slider-thumb`, Win11 42×22 ToggleSwitch, 8px rounded thin scrollbar | High-fidelity clone |
| Fonts | Prefer Segoe UI; fall back to Arial / Noto Sans on other platforms; Chinese uses available system fonts | System font fallback |

Rust cannot directly use the WinUI 3 XAML runtime, so this project uses **Tauri native window + a Fluent 2 design-token WebView UI**; Windows keeps native title bar decoration, and the app content stays as consistent as possible across platforms.

### Performance (Why It Is Faster)

The old Spigot implementation performed one big-integer division per digit and frequently queried system memory, with complexity around O(n²)–O(n³). The new version uses Chudnovsky binary splitting:

- `P(a,b)`, `D(a,b)`, and `T(a,b)` are merged recursively via divide-and-conquer; multiplication is accelerated by `dashu`'s pure-Rust `fma-ntt` NTT; left/right subtrees are computed in parallel with `rayon`, and merging uses zero big-integer clones; complexity is roughly O(n log² n).
- Precision doubles through 128 → 256 → 512 → …; each stage performs only one integer square root and one division; the previous stage's `(P,D,T)` binary-splitting tree is cached, so new stages only compute added terms; 16 guard digits + exact integer `sqrt()` guarantee every decimal digit matches the true value of π (unit tests compare against a 64-guard-digit result digit by digit).
- Memory/command checks occur at precision-stage boundaries; system memory queries are throttled to once every 80 ms instead of per digit.
- An `abort` atomic flag allows pause/reset to interrupt an in-progress stage immediately.

Release measurements (local Linux x86_64, 8 cores, `cargo test --release`):

| Decimal Digits | Chudnovsky Time | Memory Budget Limit |
| --- | --- | --- |
| 10,000 | ~4.6 ms (≈2.17M digits/s) | 64 MiB |
| 100,000 | ~78 ms (≈1.28M digits/s) | 67 MiB |
| 1,000,000 | ~0.89 s (≈1.12M digits/s) | 102 MiB |

Test environment: Linux x86_64, 8 Rayon threads, release build. The optimized divide-and-conquer merge reduced that 16M-digit stage from about 5.95 s to about 5.32 s; caching across a full doubling progression yields about a 10% gain. Run `cargo test -p pi_fluent_tauri --release benchmark_large_precisions -- --ignored --nocapture` to reproduce throughput numbers; `profile_stages` / `profile_cumulative_progression` show per-stage timings.

### Build and Run

Requirements: Rust 1.85+, Node.js 18+ (only for Tauri CLI); packaging `.exe` / `.msi` on Windows 11 requires the WebView2 runtime (built into Win11).

```bash
npm install            # Install @tauri-apps/cli
npm run dev            # Dev mode (hot reload web/)
npm run build          # Build Windows installer and executable
```

Check/test only the Rust backend (also works on Linux):

```bash
cargo check -p pi_fluent_tauri
cargo test -p pi_fluent_tauri --release
```

> Note: `cargo test --workspace --release` also compiles the preserved `legacy-egui` (eframe + wgpu and hundreds of crates), so the first cold build takes a long time; for daily validation of the new version, specify `-p pi_fluent_tauri` only.
> The current Linux environment lacks a mingw toolchain and cannot cross-compile a Windows `.exe` here; run `npm run build` on Windows 11. Result files are always saved in the directory of the running executable (in dev mode: `src-tauri/target/debug/`).

---

<a id="中文"></a>
## 中文

把原来的 egui 版重建为 **Tauri 2 + Web 前端** 的 Fluent 风格桌面应用，并把 π 算法从 Spigot 换成 **Chudnovsky 公式 + 二分（binary splitting）**，精度结果完全精确，速度提升数个数量级。窗口使用透明背景和半透明 Fluent 表面；Windows 使用 DWM 云母/亚克力效果，Linux 的透明与模糊效果由桌面合成器提供。

旧版 egui 实现完整保留在 `legacy-egui/`，仍可独立编译运行，方便对比。

### 项目结构

```text
PR/
├── Cargo.toml                 # workspace 根（src-tauri + legacy-egui）
├── package.json               # @tauri-apps/cli，npm run dev / build
├── src-tauri/
│   ├── Cargo.toml             # tauri 2 + dashu 0.6.5 (fma-ntt)
│   ├── tauri.conf.json        # 透明窗口、withGlobalTauri、frontendDist = ../web
│   ├── capabilities/default.json
│   ├── build.rs
│   ├── icons/                 # 32/128/128@2x PNG + icon.ico
│   └── src/
│       ├── main.rs            # Tauri 命令、Windows DWM 外观、关闭前保存
│       ├── pi.rs              # Chudnovsky 二分计算、工作线程、暂停/清0/保存
│       └── memory.rs          # GlobalMemoryStatusEx / /proc/meminfo 内存检测
├── web/                       # 静态前端，无需 npm 前端构建步骤
│   ├── index.html             # 两个页面：计算界面 / 内存设置
│   ├── main.js                # IPC、状态机、导航、Reveal、内存控件
│   ├── icons.js               # 自绘 Fluent/Segoe 风格 SVG 图标
│   └── styles/
│       ├── tokens.css         # Fluent 2 颜色/圆角/缓动 token，深浅色主题
│       ├── fluent.css         # NavigationView、卡片、按钮、滑块、开关、滚动条
│       └── animations.css     # Reveal 高亮、页面切换、按下回弹
└── legacy-egui/               # 旧 egui/Spigot 版本（保留）
```

### 功能（与旧版完全一致）

- **左侧自绘 NavigationView**：「计算界面」/「内存设置」（默认英文界面，可切换中文），图标 + 文字；汉堡按钮展开/折叠侧栏；蓝色竖条指示器用 `transform: translateY()` + `transition: 230ms cubic-bezier(0.2, 0, 0, 1)` 平滑滑动。
- **计算界面**：「开始计算」→「暂停计算」→「继续计算」；暂停时保留已算出的任意精度状态与结果，不从头重算，暂停期间不占 CPU；「清 0」先保存当前结果，再释放计算内存并停止线程。
- **自动保存**：完整小数位保存为 exe 同目录下的 `pi_年月日_时分秒_<位数>digits.txt`（同秒重名自动加 `_1`、`_2`）；触发内存上限、低内存或关闭窗口时也会先保存再退出。
- **内存设置**：滑块 + 左侧可键盘编辑的 MB 数值框；默认物理内存 80%（检测失败回退 4 GB）；达到上限自动保存并停止；「无上限」开关会灰掉上方设置，并在系统可用内存接近耗尽时自动保存检查点并停止。

### 视觉与动画实现要点

| 效果 | 实现方式 | 接近原生程度 |
| --- | --- | --- |
| Fluent 背景与卡片 | 半透明 CSS 表面；Windows 使用原生 DWM Mica/Acrylic，Linux 由桌面合成器处理 | 依赖桌面合成器 |
| 深/浅色自动跟随 | `prefers-color-scheme` 实时监听；Windows 同步设置 DWM 标题栏主题 | 跟随系统 |
| 窗口边框与圆角 | 内容区布局一致；Windows 使用 DWM 圆角，其他系统遵循桌面环境窗口装饰 | 原生窗口装饰 |
| NavigationView 滑动指示条 | 单元素 `transform: translateY(...)` + `230ms cubic-bezier(0.2,0,0,1)` | 高仿 WinUI 3 |
| Reveal 悬停高亮 | `pointermove` 更新 `--mx/--my`，`radial-gradient` 叠加，卡片 1px 边框光晕用 mask 裁切 | 近似（非 WinUI 3 合成器） |
| 按下回弹 / 卡片过渡 | `scale(0.98)` + `--ease-fluent`，卡片 hover 背景/边框/阴影过渡 | 高仿 |
| 页面展开 / 折叠 | `grid-template-columns` 220ms 过渡 + 标签透明度渐变 + 页面 crossfade | 高仿 |
| 滑块 / 开关 / 滚动条 | 自定义 `::-webkit-slider-thumb`、Win11 42×22 ToggleSwitch、8px 圆角细滚动条 | 高仿 |
| 字体 | 优先使用 Segoe UI，其他平台回退 Arial / Noto Sans；中文使用系统可用字体 | 系统字体回退 |

Rust 无法直接使用 WinUI 3 XAML 运行时，因此这里采用 **Tauri 透明原生窗口 + Fluent 2 设计 token 的 WebView 界面**。Linux 下是否模糊桌面壁纸由合成器决定；Niri 需要启用对应的窗口背景模糊规则，单靠 WebView CSS 无法模糊窗口外部的桌面内容。

### 性能（为什么更快）

旧版 Spigot 每产出一位都要做一次大整数除法并频繁查询系统内存，复杂度约 O(n²)–O(n³)；新版使用 Chudnovsky 公式的二分递归：

- `P(a,b)`、`D(a,b)`、`T(a,b)` 采用分治递归合并，乘法由 `dashu` 的 `fma-ntt` 纯 Rust NTT 加速；左右子树用 `rayon` 并行计算，合并时零大数克隆，复杂度约 O(n log² n)。
- 计算精度按 128 → 256 → 512 → … 倍增，每段只做一次整数开方和一次除法；缓存上一阶段的 `(P,D,T)` 二分树，新阶段只算新增项；16 位保护数字 + 精确整数 `sqrt()` 保证每一位小数都与 π 真值一致（有单元测试对照 64 位保护位结果逐位校验）。
- 内存/命令检查在每个精度阶段边界进行，系统内存查询节流到 80 ms 一次，不再按位查询。
- 支持 `abort` 原子标志，暂停/清 0 能立刻中断正在进行的阶段。

Release 实测（本机 Linux x86_64，8 核，`cargo test --release`）：

| 小数位数 | Chudnovsky 耗时 | 内存预算上限 |
| --- | --- | --- |
| 10,000 | ~4.6 ms（≈217 万位/秒） | 64 MiB |
| 100,000 | ~78 ms（≈128 万位/秒） | 67 MiB |
| 1,000,000 | ~0.89 s（≈112 万位/秒） | 102 MiB |

测试环境：Linux x86_64，8 个 Rayon 线程，release 构建。优化后的分治合并在 16M 位基准中将该阶段从约 5.95 s 降至约 5.32 s；完整倍增推进的缓存收益约 10%。运行 `cargo test -p pi_fluent_tauri --release benchmark_large_precisions -- --ignored --nocapture` 可复现吞吐数据，`profile_stages` / `profile_cumulative_progression` 可查看阶段耗时。

### 构建与运行

环境：Rust 1.85+，Node.js 18+（仅用于 Tauri CLI）；Windows 11 上打包 `.exe` / `.msi` 需要 WebView2 运行时（Win11 自带）。

```bash
npm install            # 安装 @tauri-apps/cli
npm run dev            # 开发模式（热重载 web/）
npm run build          # 打包 Windows 安装包与可执行文件
```

只检查/测试 Rust 后端（Linux 也可）：

```bash
cargo check -p pi_fluent_tauri
cargo test -p pi_fluent_tauri --release
```

> 提示：`cargo test --workspace --release` 会同时编译保留的 `legacy-egui`（eframe + wgpu 等数百个 crate），首次冷编译耗时较长；日常验证新版本请只指定 `-p pi_fluent_tauri`。
> 当前 Linux 环境没有 mingw 工具链，不能在此交叉编译 Windows `.exe`；请在 Windows 11 上执行 `npm run build`。结果文件始终保存在运行中的 exe 所在文件夹（开发模式下为 `src-tauri/target/debug/`）。
