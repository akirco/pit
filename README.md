# pit

> 🚀 一个用于从 Git 仓库中高效下载特定文件夹的命令行工具。(degit 老报错，还在开发中，后续添加模板列表功能)

## 📦 安装

### 使用 Cargo 安装 (推荐)

确保你已经安装了 [Rust](https://www.rust-lang.org/tools/install)，然后运行：

```sh
cargo install --git https://github.com/akirco/pit.git
```

## 🚀 使用指南

### 基本用法

下载整个仓库到当前目录：

```sh
pit owner/repo
```

将文件夹下载到指定目录：

```sh
pit owner/repo path/to/folder my-destination
```

指定分支进行下载：

```sh
pit -b develop owner/repo
```

使用完整的 URL：

```sh
pit https://github.com/owner/repo.git path/to/folder
```

## 📖 命令参考

| 参数          | 长参数        | 描述                                                                                   |
| ------------- | ------------- | -------------------------------------------------------------------------------------- |
| `input`       |               | 仓库的 URL 或简写 (例如 `owner/repo[/path]`)。在执行下载、查看远程或删除操作时为必需。 |
| `destination` |               | 输出目录 (默认: 当前目录)。                                                            |
| `-b`          | `--branch`    | 指定要操作的分支名 (默认: 自动检测远程主分支或`main`分支)。                            |
| `-c`          | `--cache-dir` | 指定自定义的缓存目录。                                                                 |
| `-v`          | `--verbose`   | 显示详细的执行输出。                                                                   |

## 🛠️ 工作原理

`pit` 的核心是 Git 的 **稀疏检出** 功能。

1.  **缓存**: 当你第一次请求一个仓库时，`pit` 会在你的缓存目录 (Windows 通常是 `$env:APPDATA/pit`) 中创建一个完整的 Git 仓库克隆。
2.  **稀疏检出**: 如果你只请求了某个文件夹，`pit` 会在克隆的仓库中配置稀疏检出，然后只 `pull` 你需要的那个文件夹的内容。
3.  **更新**: 当你再次请求同一个仓库时，`pit` 会直接从缓存中 `fetch` 最新的更改.
4.  **复制**: 最后，`pit` 将缓存中你需要的文件夹内容复制到指定的目标目录。

## 🤝 贡献

欢迎贡献代码！请随时提交 Issue 或 Pull Request。

## 📄 许可证

本项目采用 MIT 许可证授权 - 详见 [LICENSE](LICENSE) 文件。
