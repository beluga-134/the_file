# the_file

轻量 Windows 文件管理器：**Tauri 壳 + WebView 自绘文件列表**（XP 观感）。
由 [Tablacus Explorer](https://github.com/tablacus/TablacusExplorer)（Gaku，MIT）个人定制版演进而来——
原“Tauri 壳软嵌入 TE64 文件列表”的架构已于 2026-10-30 完成"去嵌入"切换：
文件列表完全自绘（前端 TypeScript），Rust 只做目录数据与文件操作，
不再依赖 TE64.exe 进程。原 TE 运行时已归档（见文末）。

## 运行

```
the_file.exe          # 双击即用（需 WebView2 Runtime，Win10/11 自带）
the_file.exe <路径>    # 指定启动目录（qq_codex 双击项目标签即此方式）；支持 Windows/UNC/Linux 写法
config\bookmarks.json # 常驻书签数据源，应用内增删改即时写回；改文件后"查看→刷新书签"重载
config\open_with.json # 打开方式规则：列出的代码/文本文件用指定程序（lite-xl）打开，其余走系统默认；改完即生效
```

- **单实例**：重复启动不新开窗口，启动参数转发给已运行实例（同窗口打开）
- 启动目录优先级：命令行传入目录 > 上次目录记忆（localStorage）> 猜盘根；传入目录不存在时 toast 提示并回退
- **外部打开自动累计临时书签**：qq_codex 双击项目标签等外部方式打开的目录自动置顶进"临时"组（去重）

## 功能

- **书签面板两组**：
  - 「临时」：本次会话有效（内存），组头 `+` 收藏当前文件夹，条目 hover `×` 删除
  - 「常驻」：`config\bookmarks.json` 持久化（`[{name, path}]`），增删改即时写回（原子替换），
    右键条目 →「编辑…」改名称/路径
- **地址栏输入跳转**：回车直达、Esc 回填；支持三种写法（归一化对齐 qq_codex）：
  - Windows：`E:\foo\bar`；UNC：`\\server\share`、`\\wsl.localhost\Ubuntu\…`、`\\wsl$\…`
  - Linux 风格：`/home/beluga/…` → `\\wsl.localhost\Ubuntu\home\beluga\…`；`/mnt/e/…` → `E:\…`（盘符挂载写法）
  - `~` / `~/…` → WSL 家目录
- 自绘文件列表：单击/Ctrl/Shift 多选、双击打开、**F2 行内重命名**、
  Delete/Shift+Delete 删除（回收站/永久）、Ctrl+C/X/V 剪贴板、Ctrl+A、
  右键菜单（打开方式…/复制文件地址/粘贴/新建文件夹）、表头三列排序、自然排序（file2 < file10）
- **打开方式规则**（`config\open_with.json`）：JSON 数组按顺序匹配，先命中先用——
  `ext` 不分大小写、带不带点都行，也可写完整文件名（`Makefile`），`*` = 任意文件；
  命中 → `exe` 打开（`args` 可选，`%1` = 文件路径，不写只传文件）；没命中 → 系统默认关联。
  每次打开现读，改完即生效；JSON 写坏 → toast 报错
- **拖出文件到其他窗口**（按住行拖动超过 5px 即启动原生 OLE 拖拽，dragdrop.rs）：
  与资源管理器同款体验——拖进另一 Explorer 窗口复制/移动、拖进程序发送框；
  Shift/Ctrl 修饰键强制移动/复制，Esc 取消，移动后源列表自动刷新；
  窗口内拖动不受影响（HTML5 DnD 出不了 WebView，故走 DoDragDrop 原生路径）
- **拖入文件到本窗口**（`dragDropEnabled` 桥接，WebView2 转发 OS 拖放 → `onDragDropEvent`）：
  从资源管理器/其他程序拖文件进来——落目录行 = 移入该文件夹（悬停时行高亮虚线框），
  落其他位置 = 落当前目录；同盘/同 UNC 共享根默认移动、跨根默认复制（对齐 Explorer）；
  重名避让、防拖进自身内部由 `file_paste` 统一处理；自家拖出中途拖回忽略；
  修饰键强制移动/复制暂不支持（Tauri 事件不携带键态）
- **文件类型图标按系统注册表显示**（icons.rs）：SHGetFileInfoW 类型图标 →
  PNG data URL 随目录列表下发，按扩展名缓存；无注册类型的扩展名回落 XP 手绘分类图标
- 上次目录记忆（localStorage）；自绘 XP 风标题栏 + 八向窗口拉伸
- **XP Luna 风自绘图标**（`src/xpicons.ts`，32 viewBox 渐变+高光）：金黄光滑文件夹、
  蓝窗可执行、3D 硬盘/软盘/光盘、绿色导航圆箭头等；按扩展名映射，手绘原创避免捆绑微软版权资源

## 架构

| 层 | 选型 |
|---|---|
| 壳 | Tauri 2.11.5 + WebView2，`decorations:false` 自绘标题栏 |
| 文件列表 | `src/fileview.ts` 自绘（类比 xterm.js 之于终端），零原生控件、零嵌入 |
| 文件操作 | `src-tauri/src/fileops.rs`：ShellExecuteW / SHOpenWithDialog / SHFileOperationW（回收站）等 |
| 打开方式 | `src-tauri/src/open_with.rs`：读 `config/open_with.json` → 首条命中规则 → ShellExecuteW 启动指定程序；未命中回落系统默认 |
| 拖出 | `src-tauri/src/dragdrop.rs`：OLE DoDragDrop（ShellItemArray→IDataObject + 自写 IDropSource） |
| 拖入 | WebView2 OS 拖放桥接：`onDragDropEvent` → 目录行 hit-test → `file_paste`（同根移动/跨根复制） |
| 类型图标 | `src-tauri/src/icons.rs`：SHGetFileInfoW 注册类型图标 → PNG data URL，按扩展名缓存 |
| 书签 | `src-tauri/src/lib.rs` read_bookmarks：从 exe 逐级上溯定位 `config/bookmarks.json` |

## 开发与构建（Windows 侧）

```bat
scripts\dev.ps1     :: tauri dev（热更新）
scripts\build.ps1   :: npm build + cargo release → the_file.exe
scripts\check.ps1   :: 仅 cargo check
scripts\test.ps1    :: Rust 单元测试（cargo test，纯逻辑，不起应用）
scripts\verify.ps1  :: 启动 exe + 自动截图验证
```

依赖：WebView2 Runtime、Node、Rust + MSVC Build Tools（`qq_codex/scripts/env.ps1` 自动探测）。

## TE64 运行时归档（te64-runtime.tar.zst）

原 Tablacus Explorer 定制版（含左侧竖排标签栏、roster 花名册、无边框 te64.dll、
hostbridge 嵌入插件及整套调试记录）打包在本目录 `te64-runtime.tar.zst`（本地文件，不入库；
完整源文件亦见本仓库 `main` 分支）。恢复方法：

```
tar --zstd -xf te64-runtime.tar.zst -C the_wenjian
TE64.exe
```

## License

MIT，见 [LICENSE](LICENSE)。含 Tablacus Explorer 原项目（Gaku）代码与资源的派生历史。
