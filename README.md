# AA-Check · 旅行 AA 记账 App

几个人一起旅行时的多人协作记账工具：每人随时记录花销，旅行结束时自动算出每人该 A 多少钱，并给出「谁转给谁多少」的最少转账方案。

当前仓库同时保留两条后端路径：

- **原始 Kotlin / Spring Boot 后端**：`backend/`，作为参考实现。
- **纯 Rust 后端**：`rust/backend/app`，已完成移植，HTTP 回放 **284/284**、fallback **0.0%**。

Android 客户端仍在 Kotlin/Compose 中，但 `core/data`、`ui/theme`、`ui` 的可移植逻辑已经导入 Rust，并通过 JNI 调用。

## 目录结构

```
AA-Check/
├── backend/    原始 Kotlin + Spring Boot 3 + PostgreSQL 后端
├── android/    Kotlin + Jetpack Compose Android 客户端（含 Rust JNI 调用）
├── rust/       Rust 移植：纯 Rust 后端、Android JNI 库、harness、录制用例与文档
└── docs/       规划与相关资料（ios/ 尚未包含在仓库中）
```

## 一、启动后端

两个后端都监听 `8080`，不要同时启动。Android 客户端只关心 `ServerConfig.baseUrl`，所以两边都可用。

### 方案 A：启动 Rust 后端（移植版）

最简单的方式：

```bash
rust/backend/start.sh
```

脚本会：

1. 用 `rust/backend/docker-compose.test.yml` 启动独立的测试 PostgreSQL（容器 `aacheck-rusttest-db`，端口 `55432`），并等待健康检查通过。
2. 用 `cargo build` 增量构建 `rust/backend/app`。
3. 设置环境变量后用 `exec` 启动 `aa-check-backend`，Ctrl-C / SIGTERM 可正常退出。
4. **不会触碰**原始 `backend/` 使用的 `aacheck` 数据库。

常用选项：

```bash
rust/backend/start.sh --release --port 8081
rust/backend/start.sh --reset-db                  # 只重置 aacheck_rusttest 测试库
rust/backend/start.sh --no-db --db-url postgres://aacheck:aacheck123@localhost:5432/aacheck
rust/backend/start.sh --no-build                  # 跳过 cargo build，直接运行已有二进制
rust/backend/start.sh --help
```

Rust 后端的环境变量（脚本和二进制都支持）：

| 变量 | 默认值 | 说明 |
|---|---|---|
| `PORT` | `8080` | 监听端口，绑定 `0.0.0.0` |
| `DATABASE_URL` | `postgres://aacheck_rusttest:aacheck123@localhost:55432/aacheck_rusttest` | Rust 后端默认使用独立测试库 |
| `JWT_SECRET` | 示例值 | **生产务必覆盖** |
| `UPLOAD_DIR` | `rust/backend/test-uploads` | 图片上传目录 |
| `IMAGE_URL_PREFIX` | `/images` | 返回给客户端的图片 URL 前缀 |

也可以不用脚本，直接运行：

```bash
DATABASE_URL=postgres://aacheck_rusttest:aacheck123@localhost:55432/aacheck_rusttest \
PORT=8080 \
cargo run --manifest-path rust/backend/app/Cargo.toml
```

> 注意：Rust 后端默认数据库是 `aacheck_rusttest@55432`，不是原始后端的 `aacheck@5432`。这是为了避免误改原始数据。

### 方案 B：启动原始 Kotlin / Spring Boot 后端

需要 Docker Desktop 已启动：

```bash
cd backend
docker compose up -d
./gradlew bootRun
```

服务默认跑在 `http://localhost:8080`。首次启动会用 Hibernate 自动建表（`ddl-auto: update`）。

关键配置（`backend/src/main/resources/application.yml`）：

| 项 | 默认值 | 说明 |
|---|---|---|
| `app.jwt.secret` | 示例值 | **生产务必用环境变量覆盖** |
| `app.upload-dir` | `./uploads` | 图片存储目录 |
| 数据库 | `aacheck` / `aacheck123` | 容器 `aacheck-postgres`，端口 `5432` |
| `DATASOURCE_URL` / `DATABASE_URL` | `jdbc:postgresql://localhost:5432/aacheck` | 可用环境变量覆盖 |

`backend/docker-compose.yml` 的镜像使用 `docker.m.daocloud.io/library/postgres:16-alpine`；若网络可直连 Docker Hub，可改回 `postgres:16-alpine`。

## 二、构建 & 运行 Android

### 1. 配置后端地址

打开 `android/app/src/main/kotlin/com/aacheck/app/core/AppContainer.kt`：

```kotlin
object ServerConfig {
    var baseUrl: String = "http://10.0.2.2:8080/"   // 模拟器访问宿主机
}
```

- **模拟器**：保持 `10.0.2.2:8080`。
- **真机**：改成 Mac 的局域网 IP，例如 `http://192.168.1.10:8080/`，且手机与 Mac 同一 Wi-Fi。
- 后端无需额外跨域配置（客户端请求，非浏览器）。

`ServerConfig.absoluteUrl` / `wsUrl` 现在通过 `RustBridge` 和 `AppNative` 调用 Rust JNI 库；`libapp.so` 已打包到 `android/app/src/main/jniLibs/`，覆盖 `arm64-v8a`、`armeabi-v7a`、`x86_64`。

### 2. 构建安装

```bash
cd android
./gradlew assembleDebug          # 产物在 app/build/outputs/apk/debug/app-debug.apk
./gradlew installDebug           # 已连接设备/模拟器时直接安装
```

切到真机或重新安装 Rust 库时，运行：

```bash
rust/cutover.sh                  # 重建/打包 libapp.so 并安装 debug 包
rust/cutover.sh --checklist      # 只打印用户需要手动确认的步骤
```

`rust/cutover.sh` 不会删除原始 `android/`、`backend/` 源码，也不会切换生产流量。

## 三、功能说明

- **账号**：手机号 + 密码注册登录（JWT）。
- **旅行**：创建者建旅行，生成 6 位邀请码 + 二维码，朋友输码/扫码加入。
- **记账**：金额、付款人（默认参与分摊、可取消勾选）、参与人多选、分类（餐饮/交通/门票/住宿/购物/娱乐/其他）、备注、最多 2 张图片。
- **时间线**：按天分组、倒序展示，支持按成员 / 分类过滤。
- **修改与追认**：金额/参与人/分类可被他人修改，**乐观生效**；原作者收到「原始 vs 当前」对比弹窗，可「同意」或「不同意」（标记争议、提示线下沟通）；修改人可「撤回」恢复原状。备注/图片/删除仅作者本人可操作。
- **结算**：创建者结束旅行后（也可随时查看实时结算），给出每人净额、最少转账方案、每人的分类金额组成（垫付/分摊分列）。

## 四、移植状态

> 为减小仓库体积，所有 case 录制产物和移植过程文档都未提交：harness 目录、verbatim Kotlin 源码快照、`rust/backend/app-cases/`、`cases.jsonl`、`*-inputs.jsonl` / `inputs.jsonl`、`recorded-from.json`、`.rust-anything/`、录制用 PATH shim、生成的 Facade 包装类，以及 `MAP.md` / `HANDOFF.md` / `DECISIONS.md` / `GLOSSARY.md`。若要在本地重跑 `app replay` / `gate` / `diff`，需要先恢复或重新录制这些产物。下方验证结果是清理前的实测值。

已验证的结果：

- 纯 Rust 后端：HTTP 回放 **284/284**，fallback **0.0%**。
- Android 单元门：`client-rs` **44/44**、`theme-rs` **21/21**、`ui-rs` **42/42**。
- 设备验证：arm64-v8a AVD 上 JNI 回放 **107/107** 字节一致。
- `ui-rs` 门：fmt / clippy / tests / unsafe / lockfile / size / error-cases / panics / build / api / behavior 全绿，bench **1.52x**。

范围说明：

- 后端根包、Android `util/`、Android 顶层 `app/` 已评估为「不移植」。
- Rust 后端是纯 axum 服务；Android 仍由 Activity/NavHost/Compose 承载，Compose 渲染、生命周期、实时 HTTP/WS 留在 Kotlin。
- `runTheme` / `runUi` 已在 JNI front door 中接通并验证，但还没有成为 Android 应用的实时调用方；当前实时调用的是 `ServerConfig` 的两个纯函数。

## 五、已知取舍（MVP）

- 单币种人民币；均摊（不支持自定义金额）。
- 还款转账在 App 外进行，不记录。
- 不支持踢人 / 退出旅行；图片存本地磁盘。
- 离线仅可浏览（本地缓存），写操作需在线。
- 无系统级推送（通知以 App 内弹窗 + 打开后补弹实现）。
- `ios/` 仍在规划中，当前仓库未包含 iOS 工程。

## 六、常见问题

- **Java 版本错误**：Kotlin 后端/客户端使用 JDK 21；若本机无 JDK 21 请先安装。
- **Gradle 下载失败**：`android/gradle/wrapper/gradle-wrapper.properties` 与 `backend/...` 已指向腾讯镜像；依赖仓库用阿里云镜像（见各 `settings.gradle.kts`）。
- **Rust 编译报 edition 2024**：`rust/` 下 crate 使用 Rust 2024 edition，请升级到较新的 stable Rust toolchain。
- **Android JNI 构建失败**：需要 NDK `26.1.10909125` 与三个 Android target；`rust/cutover.sh` 会封装构建、打包和安装流程。
- **测试库注册后主键冲突**：`rust/backend/seed.sql` 插入用户时没有推进 `users_id_seq`；如需验证注册成功，手动执行 `SELECT setval('users_id_seq', (SELECT max(id) FROM users));`，不要为测试用例改 seed。
- **两个后端都占 8080**：用 `PORT` 或 `--port` 改其中一个端口，并同步修改 Android 的 `ServerConfig.baseUrl`。
