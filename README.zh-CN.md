<p align="center"><img src="crates/sr-app/assets/icon.svg" width="128" height="128" alt="sr"></p>

<h1 align="center">sr</h1>

<p align="center">
自用的非官方 Signal 桌面客户端（macOS）：界面用 <a href="https://github.com/anomalyco/rune">Rune</a>，
Signal 协议用 <a href="https://github.com/whisperfish/presage">presage</a>。<br>
与 Signal Messenger LLC 无关。
</p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

![sr](docs/assets/sr-zh.png)

sr 像 Signal 官方桌面版一样，以「关联设备」的方式登录你现有的 Signal 账号，手机仍然是主设备。

## 功能

- **消息**：文字格式（粗体、斜体、删除线、等宽、剧透）、@提及、回复、表情回应、编辑、为所有人删除、转发、多选、
  置顶消息、投票、消息详情（谁已送达、谁已读）、发送失败的消息可重试
- **媒体**：应用内查看图片和视频、文件、贴纸、GIF、语音消息（录完可先试听，播放支持 1×/1.5×/2×）
- **群组**：新建、改名、换群头像、成员与管理员、群成员标签、群组链接、退出群组
- **隐私**：限时消息、一次性查看的媒体、陌生人消息请求、屏蔽、加密的本地库、可选的应用锁
- **通话**（实验性）：一对一语音通话；通话画面可缩小成聊天上方的胶囊；通话记录留在聊天里（回拨、重拨）并同步到手机；
  可选麦克风和扬声器
- **AI**：未读消息总结、语音转文字。默认在本机做（Apple 本机模型，需要 macOS 26 以上），也可以用你自己的 key 调用
  Claude、Grok、Muse Spark 或任何兼容 OpenAI 的服务。说明见 [docs/ai.md](docs/ai.md)
- **AI agent**（默认关闭）：Claude Code、Codex 等本机 agent 通过 MCP（`sr mcp`）读你分享给它的聊天、帮你发消息；
  它想发的消息先放在 Agent 对话里等你确认，也可以设成不用确认直接发（设置 → AI）。说明见 [docs/agent.md](docs/agent.md)
- 搜索（全部聊天或当前聊天）、归档、手机上的聊天文件夹、每个会话各自的草稿、快捷键
- **外观**：8 套主题，每套有浅色和深色（也可跟随系统），可选强调色；聊天列表可以收起，窗口窄时自动变成单栏
- 中英文界面，默认跟随系统语言（设置 → 通用 → 语言）
- 从签名的 GitHub Release 自动更新

不包含：视频和群组通话、快拍（Stories）、支付。

## 安装

需要 Apple 芯片的 Mac，macOS 13 或更新版本。

1. 从 [Releases](../../releases) 下载 `sr-<版本>.zip` 并解压。
2. 把 `sr.app` 拖进「应用程序」。
3. 仅第一次打开时：发布版有签名但没有经过 Apple 公证，所以 macOS 会拦下从网上下载的副本。先打开一次，再到
   「系统设置 → 隐私与安全性」点 **仍要打开**。也可以在终端运行：
   `xattr -dr com.apple.quarantine /Applications/sr.app`
4. 给本地库设一个口令，然后用手机上的 Signal 扫码（设置 → 已关联设备 → 关联新设备）。想带上历史消息，扫码后在
   手机上选「转移消息记录」。

之后的新版本会自动安装（设置 → 关于 → 软件更新），不需要再做第 3 步。

## sr 会连接哪些地方

- Signal 的服务器：收发消息等所有 Signal 功能。
- Giphy：只在你打开 GIF 面板时，经 Signal 的内容代理访问（Giphy 能看到你搜的词，看不到你的 IP）。
- 你发出的链接所指向的网站：打开了链接预览（手机上的设置）时，sr 会直接访问那个网页来生成预览，对方网站能看到你的 IP。
- 通话时：直接连接对方的设备，双方能看到彼此的 IP；打开「始终中继通话」（设置 → 通话），或者对方的聊天你还没接受时，
  只经 Signal 的中继服务器。
- GitHub：检查和下载更新。

AI agent 只能从这台 Mac 上、通过只有你的账户能打开的 socket 连到 sr，而且只在你允许时（设置 → AI）。agent 读到的内容会被它带到它要去的地方
（比如 Claude Code 会发给它用的模型）。

没有任何统计上报。消息、密钥和下载的附件都加密保存在你的 Mac 上；视频和语音播放时会解密到一个临时文件夹，下次启动时清空。
诊断日志（`~/Library/Logs/sr/diag.log`）只记录数量和状态，从不记录消息内容。

附件缓存的密钥，以及你选择保存的本地库口令，放在登录钥匙串的一个条目里。没有 Apple 开发者团队签名的应用，macOS 只能靠程序的指纹来认，
所以本来每次更新后都会要你输入登录密码。sr 的做法是：即将被替换的旧版本把条目里的内容直接交给新版本，只交给用同一张证书签名的程序，
新版本再存成自己名下的钥匙串条目。旧版本没机会交接时（比如手动替换了应用），钥匙串还是会问一次。

## 从源码构建

装好 `rust-toolchain.toml` 指定的 Rust 工具链后，运行 `scripts/install-app.sh`，会构建 sr 并安装成
`~/Applications/sr.app`。第一次运行时，会在登录钥匙串里添加一个自签名的代码签名身份「sr release」。

## 发布新版本

给维护者看的。改 `Cargo.toml` 里 `[workspace.package]` 的 version，写好 `docs/releases/<版本>.md`，提交后运行
`scripts/release.sh`。脚本会先实测内存（`scripts/mem-check.sh`：无头滚动一个 300 张图的聊天），超出预算就不发布。
应用只会安装用更新密钥签过名的安装包。密钥由 `sr-app --release-keygen` 生成，放在仓库之外；
公钥在 `crates/sr-app/src/update.rs`。

## 目录

| 路径 | 内容 |
|---|---|
| `crates/sr-app` | 应用本体 |
| `crates/sr-backend`、`crates/sr-ui`、`crates/sr-bench-rune`、`bench/` | 早期的可行性验证和性能测试（[docs/spike.md](docs/spike.md)） |

## 许可

AGPL-3.0-only。应用图标是为 sr 原创的。
