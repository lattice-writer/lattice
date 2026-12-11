# Lattice 使用指南

Lattice 是一款 Mac 上的 LaTeX 和 Typst 论文写作应用。论文始终是磁盘上的普通文件夹；Lattice 在旁边加上 PDF、论文库与引用、版本历史、Overleaf 同步和 AI 助手。

本指南介绍 Mac 上的 Lattice，按任务分页，每页讲一件事。Lattice 更新频繁，指南会随每个版本一起更新；**帮助 › Lattice 新功能** 列出当前版本的改动。在 Lattice 中可以从 **帮助 › 使用指南** 打开本指南。English: [Lattice User Guide](../README.md).

## 快速上手

- [快速上手](getting-started.md)：安装 Lattice 和 TeX，打开或新建项目，「上手」清单。
- [面板与工作区](workspaces.md)：排列面板、保存布局、重命名或删除工作区。

## 写作

- [写作](writing.md)：编辑器、源码与可视化模式、大纲、代码文件和笔记。
- [白板](boards.md)：项目里的白板。
- [历史与版本对比](history.md)：撤回任何改动、保存版本、对比两个版本、跟踪修订。

## 编译与 PDF

- [编译与排错](building.md)：`⌘S`、源码旁边的 PDF、编译问题、临时文件、导出。
- [Typst 文档](typst.md)：编写和编译 `.typ` 文件。

## 引用与论文库

- [引用与论文库](citations.md)：`⌘⇧K` 与 `⌘⇧L`、`bibcite` 如何解析与核验引用、论文库、Zotero 与检查引用。

## AI 助手

- [AI 助手](agent.md)：用 Claude Code、Codex 或自己的模型修改论文、制作自定义面板与调整界面。
- [让命令行工具用上 Lattice 的工具](agent-cli.md)：通过 MCP 把项目的文件、选区、编译诊断和参考文献交给终端里的命令行工具。

## Overleaf 与远程访问

- [Overleaf 同步](overleaf.md)：打开或上传 Overleaf 项目、同步规则、`.overleafignore` 与 Git 桥接同步。
- [Web UI 与远程访问](web-ui.md)：在 Linux 服务器上配合 Lattice-web-ui 无头运行，或在浏览器中打开工作区。

## 设置

- [设置与快捷键](settings-and-shortcuts.md)：每项设置在哪里（含终端与界面定制）、值得先记住的快捷键。
- [插件与主题](plugins-and-themes.md)：主题、代码主题、命令插件、API 第 2 级面板与 AI 助手自建面板。

## 常见问题

- [常见问题与排错](troubleshooting.md)：出问题时先试什么，以及如何报告。

## 开发插件

写给想制作插件或主题、并上架到 Lattice 市场的人。

- [第一个插件](plugin-development.md)：做一个 hello-world 插件，从文件夹运行它，查看它的日志。
- [插件清单与 API](plugin-reference.md)：权限、调用 Lattice、返回结果和操作。
- [发布插件](plugin-publishing.md)：可复现的打包、向注册表提交 pull request、审核、签名、更新和紧急停用。
- [制作主题](theme-development.md)：编写 `lattice-theme.json`，试用并发布。

> 截图是浅色模式下的 Lattice，打开的是自带的教程论文。不同版本和主题下，你的窗口可能略有差别。Windows 和 Linux 上的 Lattice 仍是经典版本，外观大体相同，但有些地方与本指南不同，这里不作介绍。
