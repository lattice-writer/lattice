# Web UI 与远程访问

Lattice 可以把完整的工作区提供给浏览器使用——既可以在本机浏览器中打开，也可以在无桌面的 Linux 服务器上配合 [Lattice-web-ui](https://github.com/lattice-writer/lattice-web-ui) 运行，让你用笔记本、平板或手机随时编辑和编译论文。

![Lattice Web UI 如何将无头 Linux 实例提供给浏览器访问](../images/diagram-web-ui.svg)

## 在 Linux 服务器上运行 Lattice

在没有桌面环境的 Linux 工作站或服务器上，Lattice AppImage 可以以无头模式运行在反向代理或 [Lattice-web-ui](https://github.com/lattice-writer/lattice-web-ui) 后面。论文文件、TeX Live 和 Git 历史都留在服务器上，浏览器通过 HTTPS 连接。

1. 在虚拟显示环境（`Xvfb`）下使用 `--browser-host --headless` 启动 Lattice：

```bash
xvfb-run -a ./Lattice_*.AppImage --browser-host --headless
```

2. 如果反向代理或网关通过公网域名提供访问，加上 `--browser-public-origin`（可重复指定）让 Lattice 接受该来源的请求：

```bash
xvfb-run -a ./Lattice_*.AppImage \
  --browser-host --headless \
  --browser-public-origin https://lattice.example.com
```

3. 在回环端口前放置带身份验证的网关（例如 [Lattice-web-ui](https://github.com/lattice-writer/lattice-web-ui)），确保只有你自己能访问。

> [!IMPORTANT]
> 指定 `--browser-public-origin` 后，反向代理或网关的登录认证就是 Lattice 前唯一的屏障。切勿在没有身份验证的情况下将回环端口直接暴露到公网。

> [!NOTE]
> 如果在没有显示器的环境下直接运行 `--browser-host --headless`，Lattice 会明确提示在 `Xvfb` 下启动并立即退出，不会卡住。

## 在 Mac 上用 Lattice-web-ui 插件一键打开

如果你既在远程 Linux 服务器上运行 Lattice，又在 Mac 上使用 Lattice，可以在 **设置 › 插件 › 浏览** 中安装 **Lattice-web-ui** 插件。它会在命令面板（`⌘K`）里增加两条命令：

- **Lattice-web-ui: Set workspace address…** — 保存远程服务器地址（支持带路径前缀）。
- **Lattice-web-ui: Open workspace** — 直接在浏览器中打开保存好的远程工作区。

## 在本机浏览器中打开

在经典桌面版里，**在浏览器中打开** 会通过本机回环桥（`127.0.0.1`）把当前工作区交给默认浏览器。当你交回工作区或关闭标签页时，桌面窗口会无缝接回。单独使用 `--browser-host`（不加 `--headless`）启动时，Lattice 不会打开桌面窗口，只为浏览器提供入口。

## 无头模式的行为说明

无头模式面向单个浏览器标签页设计，不依赖多个桌面窗口：

| 功能 | `--browser-host --headless` 下的行为 |
| --- | --- |
| **打开项目** | 所有项目都在同一个浏览器标签页中打开（**在此窗口打开**）。 |
| **链接与弹窗** | 外部链接直接在浏览器中打开；确认框和提示框渲染在标签页内。 |
| **编译与 Git** | 直接在 Linux 服务器上运行，使用服务器本机的 TeX Live 和 Git。 |
| **仅限桌面的系统弹窗** | 系统文件夹选择器、**导入文件…**、**在文件管理器中显示** 以及 Overleaf 的原生登录窗口会给出清晰提示并拒绝，而不会弹到隐藏的虚拟屏幕上。 |

> [!TIP]
> 在无头 Linux 服务器上，可以通过路径直接打开项目，或在终端中用 Git 克隆项目。如果无法使用原生登录窗口，也可以通过 [Overleaf 的 Git 桥接](overleaf.md#通过-git-同步) 同步项目。
