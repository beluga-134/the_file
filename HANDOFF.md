# HANDOFF — the_wenjian（the_file）

## 1. 任务目标
the_file 打开文件按配置走：代码/文本文件 → `the_code\app` 那份 lite-xl，其余系统默认；右键加「复制文件地址」。

## 2. 已完成（2026-11-29）
- 配置：`E:\qq_codex\the_wenjian\config\open_with.json`（每次打开现读，改完即生效，不用重启）
- 实现：`E:\qq_codex\the_wenjian\src-tauri\src\open_with.rs`（读规则 / 匹配 / 拼启动命令，含 8 个单元测试）；
  `fileops.rs` 的 `shell_open` 先查规则、没命中回落系统默认；`lib.rs` 抽出通用 `config_path()`
- 右键「复制文件地址」：`E:\qq_codex\the_wenjian\src\fileview.ts` 的 `copyAddresses`
- 脚本：`E:\qq_codex\the_wenjian\scripts\test.ps1`（cargo test）；`build.ps1` 第 4 步支持 the_file 开着时换 exe
  （旧的改名 `the_file.old.exe`，退出后可删，下次编译也会自动清）
- 验证：单元测试 8/8 通过（含直接拿实际配置文件试匹配的那条）、编译通过、新 exe 已换上（`the_file.exe`，2026-11-29 20:31，13362688 字节）
- 口径记录：`E:\qq_codex\the_wenjian\DECISIONS.md`
- `tmp/`（一次性诊断脚本）已按用户要求删除；`the_file.old.exe` 已删
- 本次改动已提交到分支 `builtin-filemanager`；推送走 Git Data API（规程见 skill `github-pat`）

## 3. 进行中
无后台任务。

## 4. 坑与红线
- 系统默认程序（注册表 UserChoice）带校验，脚本写不进去——别走这条路，用 config
- 测试构建和正式构建的 cargo 缓存不通用：`scripts\test.ps1` 改依赖后首跑会整棵重编（本次约 2 分钟）
- 一次性脚本放 `tmp/`，用完即删（用户明确要求"垃圾文件删除"）

## 5. 下次入口
1. 先读 `DECISIONS.md`，再看 `config\open_with.json`
2. 只改规则 → 不用重编；改了 Rust/TS → 跑 `E:\qq_codex\the_wenjian\scripts\build.ps1`，然后重开 the_file
3. 用户若反馈"双击没进 lite-xl"或"右键没有复制文件地址"：先确认 the_file 是否已重开成新版
   （`the_file.exe` 时间戳 2026-11-29 20:31），再看 toast 报错文案
