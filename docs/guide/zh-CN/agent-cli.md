# 让命令行工具用上 Lattice 的工具

在 Lattice 终端里运行的编码命令行工具——`claude`、`codex`、`agy`——有自己的终端界面、技能、子代理和斜杠命令, 这也正是你用它的原因。它没有的, 是 Lattice 眼里的项目: 打开的文档和光标、编译诊断、编译出的 PDF 页码、由 Lattice 核实的参考文献。**设置 › AI 助手 › MCP** 页底部的 **终端里的 Lattice 工具** 一节通过 [MCP](https://modelcontextprotocol.io) 把这些借给它, 而 Claude Code 这类工具本来就讲这个协议。

宿主默认**关闭**。打开后, Lattice 在自己的支持目录里监听一个套接字: 权限 `0600`, 所在目录只有你能读, 而且只在 Lattice 运行且宿主开着时存在。关掉宿主, 套接字立刻关闭。

## 配置

1. 打开 **设置 › AI 助手 › MCP**, 在连接列表下面的 **终端里的 Lattice 工具** 一节里打开 **MCP 宿主** 开关。Lattice 会先告诉你客户端能做什么; 每次调用都会写进日志, 同一节可以打开日志。
2. 复制页面上的 **配置命令**, 在终端里运行:

   ```
   claude mcp add lattice -- "/Applications/Lattice.app/Contents/MacOS/lattice-mcp-bridge" "/Users/you/Library/Application Support/app.leo1oel.lattice/mcp/6f0c…e9.sock"
   ```

   命令里有两个东西: 一个是桥接程序, 就在 Lattice 自己的程序旁边, 只负责转发消息; 另一个是本次运行的套接字。路径和套接字名里的令牌都是 Lattice 自己起的, 页面会填好, 直接复制即可。
3. 在 Lattice 的终端里(`` ⌃` ``)启动 `claude`, 让它读一个文件, 或者输入 `/mcp` 看 `lattice` 是否已连接。工具会显示为 `mcp__lattice__read_file` 等。

其他 MCP 客户端用的是同样的两个参数——先桥接程序, 再是套接字——在它注册服务器的地方填入即可。Lattice 退出后套接字随之消失: 那次运行结束了, 用旧路径注册的客户端要改成新的路径, **设置 › AI 助手 › MCP** 的 **终端里的 Lattice 工具** 一节会再显示一次。

## 它能做什么

读取:

- `read_file`——打开项目里的文本文件。
- `read_document`——最前面的文档, 它的路径、全文和光标位置。
- `read_selection`——你选中的内容和所在行。
- `compile_status`——上一次编译的结果, 以及每个问题的文件、行号、级别和说明。
- `pdf_position`——屏幕上编译出的 PDF 的页码和总页数。
- `search_literature`、`cite`、`upgrade_bibliography`——和 AI 助手面板里同样的文献检索与参考文献改动: 引用由 Lattice 解析和核实, `upgrade_bibliography` 把预印本换成正式发表记录。

写入:

- `write_file`——在打开的项目里写文本文件, 新建或覆盖。
- `reveal_line`——把光标放到打开文档的某一行并滚动到可见处, 让你看到命令行工具在说什么。

其他都碰不到。项目外的路径会被拒绝, 想用 `..` 离开项目也一样。参考文献的 `.bib` 文件不可写: 条目只能通过 `cite` 和 `upgrade_bibliography` 加入, 这两个会解析并核实。图片、幻灯片、白板和 Overleaf 都没有工具, 也打不开别的项目。

同一时间只服务一个客户端: 一个命令行工具连着时, 第二个连接会被拒绝并说明原因, 这样另一个终端里误开的 `claude` 不会抢走你正在用的那个。

## 日志

每次调用都会写进 Lattice 的日志(**设置 › 日志**, 或 **设置 › AI 助手 › MCP** 里 MCP 宿主一节的 **打开日志**), 一行一条, 记工具名、它碰到的路径, 以及是否被拒绝。日志不保存文件内容。

## 与 AI 助手的工具差在哪里

AI 助手面板的工具来自 Synara, 而 Synara 在自己的源码里声明这些工具, Lattice 以固定版本打包它。这个宿主在 Lattice 里声明工具, 所以两份清单是分别写的: 参考文献工具跑的是同一份代码(Lattice 两条路都会解析并核实每个引用), 但加到一边的工具不会自动出现在另一边。命令行工具拿到的是上面这些写作相关的工具; 面板保留它原有的画布、幻灯片、图片和 Overleaf 工具。
