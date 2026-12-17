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
├── docker/     容器启动用的数据库初始化脚本
├── docker-compose.yml  一键启动（db + Rust 后端，可选 Kotlin 后端）
└── docs/       规划与相关资料（ios/ 尚未包含在仓库中）
```

## 一、容器一键启动（推荐）

在仓库根目录执行：

```bash
cp .env.example .env        # 可选，按需改端口 / 密码 / JWT_SECRET
docker compose up -d        # 首次会构建镜像，需要几分钟
```

一条命令起来的东西：

| 服务 | 内容 | 宿主机端口 |
|---|---|---|
| `db` | PostgreSQL 16，首次自动导入 `rust/backend/seed.sql`（建表 + 种子数据）与序列修复 | `5433` |
| `backend` | 纯 Rust 后端（多阶段构建，运行镜像只含二进制） | `8080` |

图片目录 `./backend/uploads` 挂载到后端的 `/data/uploads`，原有图片直接可用；数据库用命名卷 `aa-check_pgdata` 持久化。

常用命令：

```bash
docker compose ps                        # 健康状态：db 用 pg_isready，后端用 /healthz
docker compose logs -f backend
docker compose exec db psql -U aacheck -d aacheck
docker compose --profile kotlin up -d    # 额外把原始 Kotlin 后端也放进容器，映射 8081
docker compose down                      # 停服务，保留数据库卷
docker compose down -v                   # 彻底重置：删库并重新执行 initdb 脚本
```

关于「什么能放容器」：

- **能进容器**：数据库、两个后端、建表/种子数据初始化、图片持久化、健康检查。原始 Kotlin 后端默认不启动，用 `--profile kotlin` 打开，端口 `8081`，与 Rust 后端共用一个库、同一份 `JWT_SECRET`。
- **必须留在宿主机**：Android 客户端运行（模拟器/真机、`adb`、Android SDK/NDK、USB 连接）、`./gradlew installDebug` / `rust/cutover.sh`、Gradle/Cargo 本地增量构建、`rust-anything` 回放与录制工具链（配置里含宿主机绝对路径）、`db-reset.sh` / `db-dump.sh` 这类控制宿主机 Docker 的运维脚本。
- 客户端连接地址不变：模拟器默认 `http://10.0.2.2:8080/`，真机用 Mac 局域网 IP（容器已把 8080 映射到宿主机）。

> 容器化启动与宿主机启动（`start.sh` / `bootRun`）二选一，两者都占 `8080`。旧的 `backend/docker-compose.yml`、`rust/backend/docker-compose.test.yml` 仍服务于这些开发脚本，不需要也不建议与根 compose 一起启动。
> WebSocket 广播是进程内内存实现，保持单实例，不要给后端加 `replicas`。

## 二、宿主机启动后端（开发/调试）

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

## 三、构建 & 运行 Android

### 1. 配置后端地址

后端地址由 `BuildConfig.BASE_URL` 提供，默认是 `http://10.0.2.2:8080/`（模拟器访问宿主机），无需改代码：

```bash
cd android
./gradlew installDebug                                     # 模拟器（默认）
./gradlew installDebug -PbaseUrl=http://192.168.1.10:8080/  # 真机，Mac 局域网 IP
```

也可用环境变量 `AA_CHECK_BASE_URL`。地址必须保留尾斜杠（Retrofit 要求）；`https` 会自动对应 `wss`，JNI 库无需重建。

- **模拟器**：保持默认 `10.0.2.2:8080`。
- **真机**：填 Mac 的局域网 IP，且手机与 Mac 同一 Wi-Fi；后端用 `rust/backend/start.sh` 在本地启动。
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

## 四、功能说明

- **账号**：手机号 + 密码注册登录（JWT）。
- **旅行**：创建者建旅行，生成 6 位邀请码 + 二维码，朋友输码/扫码加入。
- **记账**：金额、付款人（默认参与分摊、可取消勾选）、参与人多选、分类（餐饮/交通/门票/住宿/购物/娱乐/其他）、备注、最多 2 张图片。
- **时间线**：按天分组、倒序展示，支持按成员 / 分类过滤。
- **修改与追认**：金额/参与人/分类可被他人修改，**乐观生效**；原作者收到「原始 vs 当前」对比弹窗，可「同意」或「不同意」（标记争议、提示线下沟通）；修改人可「撤回」恢复原状。备注/图片/删除仅作者本人可操作。
- **结算**：创建者结束旅行后（也可随时查看实时结算），给出每人净额、最少转账方案、每人的分类金额组成（垫付/分摊分列）。

## 五、移植状态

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

## 六、已知取舍（MVP）

- 单币种人民币；均摊（不支持自定义金额）。
- 还款转账在 App 外进行，不记录。
- 不支持踢人 / 退出旅行；图片存本地磁盘。
- 离线仅可浏览（本地缓存），写操作需在线。
- 无系统级推送（通知以 App 内弹窗 + 打开后补弹实现）。
- `ios/` 仍在规划中，当前仓库未包含 iOS 工程。

## 七、常见问题

- **Java 版本错误**：Kotlin 后端/客户端使用 JDK 21；若本机无 JDK 21 请先安装。
- **Gradle 下载失败**：`android/gradle/wrapper/gradle-wrapper.properties` 与 `backend/...` 已指向腾讯镜像；依赖仓库用阿里云镜像（见各 `settings.gradle.kts`）。
- **Rust 编译报 edition 2024**：`rust/` 下 crate 使用 Rust 2024 edition，请升级到较新的 stable Rust toolchain。
- **Android JNI 构建失败**：需要 NDK `26.1.10909125` 与三个 Android target；`rust/cutover.sh` 会封装构建、打包和安装流程。
- **测试库注册后主键冲突**：`rust/backend/seed.sql` 插入用户时没有推进 `users_id_seq`；如需验证注册成功，手动执行 `SELECT setval('users_id_seq', (SELECT max(id) FROM users));`，不要为测试用例改 seed。根 compose 的 `docker/postgres/02-sequences.sql` 已在建库时统一修复，容器启动不受此问题影响。
- **两个后端都占 8080**：用 `PORT` 或 `--port` 改其中一个端口，并同步修改安卓端的 `-PbaseUrl`；容器里两个后端都监听 8080，但 `--profile kotlin` 映射到宿主机 `8081`，不冲突。

