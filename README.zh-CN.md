# vicerpf：类似 OpenIV 的 GTA VI RPF9 归档工具（中文说明）

> 本文是 [英文 README](README.md) 的中文翻译，内容以英文版为准。如两者不一致，请以英文版为准。

[![Latest release](https://img.shields.io/github/v/release/0x000NULL/vicerpf?label=release)](https://github.com/0x000NULL/vicerpf/releases/latest) [![GitHub downloads](https://img.shields.io/github/downloads/0x000NULL/vicerpf/total?label=GitHub%20downloads)](https://github.com/0x000NULL/vicerpf/releases) [![License: MIT](https://img.shields.io/github/license/0x000NULL/vicerpf)](LICENSE)

![在 vicerpf 桌面窗口里做第一个模组：用 PNG 替换一张贴图，然后 Build and install](https://projects.ethanaldrich.net/vicerpf/screenshots/first-mod.gif)

| 3D 模型预览，可导出 glTF | 地图文件以 XML 打开，可直接编辑 |
|---|---|
| ![vicerpf 窗口中打开的 3D 模型](https://projects.ethanaldrich.net/vicerpf/screenshots/window-model.png) | ![vicerpf 窗口中以 XML 打开的地图文件](https://projects.ethanaldrich.net/vicerpf/screenshots/window-xml.png) |

项目页面、发布镜像和 RPF9 格式说明：**[projects.ethanaldrich.net/vicerpf](https://projects.ethanaldrich.net/vicerpf/)**

**同一作者的其他 GTA VI 工具：**

- [ViceHook](https://github.com/0x000NULL/vicehook)：GTA VI 故事模式的脚本钩子、.asi 插件加载器和 ViceMenu 内置菜单（修改器），适用于任意 Xbox 兼容层下的 Xbox Series 版。[项目页面](https://projects.ethanaldrich.net/vicehook/)
- [GTA VI 存档编辑器](https://projects.ethanaldrich.net/gta6-save-editor/)：在浏览器中编辑 GTA VI 故事模式存档，无需安装（[源代码](https://github.com/0x000NULL/gta6-save-editor)，MIT）。
- 格式解析（英文）：[RPF9 归档](https://projects.ethanaldrich.net/vicerpf/FORMAT.txt.html)（也见 [docs/FORMAT.md](docs/FORMAT.md) 和博文 [Reverse-engineering GTA VI's RPF9 archive format](https://ethanaldrich.org/blog/rpf9-format)）、[NATIVES.txt](https://projects.ethanaldrich.net/vicehook/NATIVES.txt.html)（GTA VI 的原生函数和脚本虚拟机）、[存档文件](https://projects.ethanaldrich.net/gta6-save-editor/FORMAT.txt.html)

一个类似 OpenIV 的工具，用于 GTA VI（Xbox Series 1.0.2.1）的 RPF9 归档：包括桌面窗口和命令行程序，可以提取、
搜索、挂载、转换和重新打包游戏文件。它解密归档的文件表和文件数据，解压缩，遍历嵌套归档，按名称显示条目，并写出
修改后的归档副本。

密钥和密码表在工具运行时从你自己的 `game_scarlett_master.exe` 读取（在归档上层目录中查找，或用 `--exe` 指定）。
本仓库中不包含任何来自游戏的内容。

## 下载地址

vicerpf 只从两个地方发布：[GitHub 上的 releases](https://github.com/0x000NULL/vicerpf/releases) 和
[projects.ethanaldrich.net/vicerpf/releases](https://projects.ethanaldrich.net/vicerpf/releases/) 上的镜像。两处都在
`SHA256SUMS` 里列出每个文件的 SHA-256。从其他地方拿到的副本不是我发布的。

GitHub 上有几个仓库排在真正的 GTA VI 工具旁边，看起来像恶意软件：两个叫 OpenIV，一个自称 PC 移植版。它们链接到安装程序。不要运行。

Install a mod someone else made: [English steps](README.md#install-a-mod-someone-else-made)

## 5 分钟做出第一个模组

适用于在 Windows 上通过任意 Xbox 兼容层（VIctory、darner、larp 及其分支）运行的 Xbox Series 版 GTA VI（1.0.2.1）。

1. 从 [releases](https://github.com/0x000NULL/vicerpf/releases) 下载 `vicerpf-v<version>-windows-x64.zip`，
   解压到任意位置。
2. 双击 `vicerpf.exe`。按提示选择游戏文件夹（包含 `game_scarlett_master.exe` 的文件夹）；它会被记住。第一次启动
   还会构建一次名称列表（需要几分钟），这样条目会按名称显示。
3. 在窗口中点击 **Changes**，选择你使用的启动器：VIctory、larp、darner 或 VODKA。选择 VODKA 时，它会让你指定 `vodka.exe`
   所在的文件夹。它会记住你的选择。如果它随后警告模组加载器缺失，点击 **Download the mod loader**（下载加载器并校验）：mods 文件夹中没有
   `vicerpf_mods.dll` 时，游戏遇到重建的归档会停止。
4. 在搜索框中输入 `pausemenu_textures`，打开这个纹理字典。点击某个纹理的 **PNG** 把它保存下来。
5. 修改这个 PNG（保持尺寸不变），然后把它拖放到该纹理的图片上。**Changes** 现在显示 1。
6. 在 Changes 面板中为模组命名，然后点击 **Build and install**。它会被放进你所选启动器的 mods 文件夹。
   要换成另一个启动器，点击 **Installed mods** 下的 **Change**。
7. 像平常一样在你的兼容层下启动游戏并打开暂停菜单：菜单第一页的图标来自这个字典，所以你修改过的图标会显示在那里。

要撤销，在 Changes 面板中点击该模组旁边的 **Uninstall**。文本（某个表的标签）、声音（WAV、Ogg、FLAC 或 MP3 文件）和其他条目也用同样的方法替换，`new_<名称>.wav` 则往声音包里加一个新声音（`.patch.json` 文件只改条目的一部分，所以两个模组可以往同一个列表里各加一项；ragetools、LML 和 forge9 的包也能这样安装）：
[Desktop app](docs/REFERENCE.md#desktop-app) 和 [Mods](docs/REFERENCE.md#mods)（英文）说明了每种条目接受什么。

## 用法

```
vicerpf names build H:\GTA6\GTA6.Xbox.v1.0.2.1     # once: collect names from your copy (about 16 min)
vicerpf names stats H:\GTA6\GTA6.Xbox.v1.0.2.1     # how many entries of each archive have a name
vicerpf names stats H:\GTA6\GTA6.Xbox.v1.0.2.1 --unnamed   # archives and entry types by unnamed entries

vicerpf info  common.rpf
vicerpf ls    levels.rpf -r -l              # -r: inside nested archives, -l: sizes and storage
vicerpf cat   common.rpf/data/version.txt
vicerpf cat   --raw appdata0.rpf/092df78629f7833a   # stored bytes, undecoded; unnamed entries by hash
vicerpf extract data.rpf -o out -r          # -r: nested archives' contents instead of the .rpf files
vicerpf extract common.rpf -p "*.meta"
vicerpf find  H:\GTA6\GTA6.Xbox.v1.0.2.1 "*picador*"
vicerpf verify H:\GTA6\GTA6.Xbox.v1.0.2.1        # signatures, layout, names; --data decodes everything, --deep reads it
```

上面各命令的作用：`names build` 从你的游戏副本收集名称（只需一次，约 16 分钟）；`names stats` 显示每个归档有多少
条目已命名（`--unnamed` 按未命名条目列出归档和条目类型）；`info` 显示归档信息；`ls` 列出条目（`-r` 进入嵌套归档，
`-l` 显示大小和存储方式）；`cat` 输出一个条目（`--raw` 输出未解码的存储字节，未命名条目按哈希指定）；`extract`
提取条目（`-r` 提取嵌套归档的内容而不是 .rpf 文件本身，`-p` 按模式筛选）；`find` 在整个游戏文件夹中查找；`verify`
检查签名、布局和名称（`--data` 解码全部内容，`--deep` 读取全部内容）。

路径先指定磁盘上的归档，然后是其中的条目，可以穿过嵌套归档：
`levels.rpf/levels/americas/vehicles/vehicles_cars_sedan.rpf/stanierg2_roofext_taxi_cv_01.zft`。
路径中最短的、是文件的前导部分就是归档，因此系统接受的任何形式都可以（驱动器、相对于当前目录的文件夹、
`/home/...`、`\\server\share\...`、`\\?\H:\...`）。提取的条目会放到输出文件夹下各自的路径中。

其余内容都在 [docs/REFERENCE.md](docs/REFERENCE.md)（英文）：[Names](docs/REFERENCE.md#names)、[Browse](docs/REFERENCE.md#browse)、[In the browser](docs/REFERENCE.md#in-the-browser)、[Desktop app](docs/REFERENCE.md#desktop-app)、[Convert](docs/REFERENCE.md#convert)、[Plugins](docs/REFERENCE.md#plugins)、[Mount](docs/REFERENCE.md#mount)、[Search and compare](docs/REFERENCE.md#search-and-compare)、[Scripting and AI agents](docs/REFERENCE.md#scripting-and-ai-agents)、[Writing](docs/REFERENCE.md#writing)、[Mods](docs/REFERENCE.md#mods)、[Verify](docs/REFERENCE.md#verify)、[Performance](docs/REFERENCE.md#performance)、[Testing](docs/REFERENCE.md#testing)、[Limits](docs/REFERENCE.md#limits)。
想为用户安装 vicerpf 模组的启动器和模组网站请看 [docs/LAUNCHERS.md](docs/LAUNCHERS.md)（英文）。

限制摘要：在 Xbox Series 1.0.2.1 上测试过；PS5 01.002.001 也能读取（归档和贴图），但 PS5 的模组没有试过；游戏只能通过模组加载器接受重建的归档，而加载器
会关闭游戏的签名检查（每个条目大小不变的模组会原位写入，签名检查保持开启）；模型从 glTF 写回时只能保持相同的三角形；动画片段写回时须保持相同的骨骼和帧数。完整列表见 [Limits](docs/REFERENCE.md#limits)（英文）。

## 开发者部分（摘要）

- [Library and Python](README.md#library-and-python)：`core/` 是 `vicerpf-core` crate，提供除命令行之外的全部功能
  （打开、解码、命名、验证、重建），供其他工具在其上构建；`py/` 是基于它的 Python 模块（用
  `maturin build --release -m py/Cargo.toml` 构建，或使用发布中的 wheel）。英文版有 Rust 和 Python 的示例代码。
- [Build](README.md#build)：用 `cargo build --release` 构建。格式说明在 [docs/FORMAT.md](docs/FORMAT.md)（英文），
  包括每种条目类型、其处理程序在游戏中的地址，以及 `convert` 读取的格式；`tools/rpfdump` 是用来导出解密后文件表、
  以确认格式的一次性 VIctory 模组。
