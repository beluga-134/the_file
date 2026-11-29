# DECISIONS — the_wenjian（the_file）

## 打开方式：代码/文本文件用哪个程序打开

- 时间：2026-11-29
- 操作：the_file 加「打开方式规则」配置；代码/文本文件指定用 `the_code\app` 那份 lite-xl，其余先走系统默认
- 结果：规则在 `config/open_with.json`（JSON 数组按顺序匹配，先命中先用；没命中 → 系统默认关联；每次打开现读，改完即生效）。
  代码/文本文件 → `E:\qq_codex\the_code\app\lite-xl.exe`；实现 `src-tauri/src/open_with.rs`
- 否决：① 改系统默认程序 / 注册表（要的是 the_file 自己的配置，且系统默认程序带校验，脚本写不进去）；
  ② `E:\qq_codex\lite-xl-win\lite-xl.exe`（改口指定 the_code\app 那份）
- 状态：现行
