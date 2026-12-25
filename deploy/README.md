# 本地开发基础设施

单机 Docker Compose 编排 MySQL 8.4、Redis 7、Qdrant，供本地开发与测试使用。

## 服务

| 服务 | 镜像 | 容器内端口 | 默认宿主机端口 | 数据卷 |
|---|---|---|---|---|
| mysql | `mysql:8.4` | 3306 | `${MYSQL_PORT:-3306}` | `mysql-data`（`/var/lib/mysql`） |
| redis | `redis:7-alpine` | 6379 | `${REDIS_PORT:-6379}` | `redis-data`（`/data`，开启 AOF） |
| qdrant | `qdrant/qdrant:latest` | 6333 / 6334 | `${QDRANT_HTTP_PORT:-6333}` / `${QDRANT_GRPC_PORT:-6334}` | `qdrant-data`（`/qdrant/storage`） |

MySQL 默认字符集 `utf8mb4`、排序规则 `utf8mb4_0900_ai_ci`，首次初始化自动建库 `${MYSQL_DATABASE:-bee_admin_test}`。Redis 开启 `appendonly yes` 与 `maxmemory-policy noeviction`。三者同属 `ak-net` 网络。

## 启动

```bash
cd deploy
cp .env.example .env    # 修改 MYSQL_ROOT_PASSWORD；如本机端口被占用，修改下方 PORT 变量
docker compose config >/dev/null && echo config-ok
docker compose up -d
docker compose ps        # 等待三个服务均为 healthy
```

验证：

```bash
docker compose exec -T redis redis-cli ping
curl -sf http://127.0.0.1:6333/collections
```

默认宿主机端口为 3306 / 6379 / 6333 / 6334，均仅绑定 `127.0.0.1`（不对外网/局域网暴露）。若本机端口已被其他服务占用，在 `deploy/.env` 中改为其他端口（例如 `MYSQL_PORT=13306`、`REDIS_PORT=16379`、`QDRANT_HTTP_PORT=16333`、`QDRANT_GRPC_PORT=16334`），后续探测与连接串使用修改后的端口。

## 停止与重置

```bash
cd deploy
docker compose down      # 停止并删除容器，保留数据卷
docker compose down -v   # 停止并删除容器与数据卷（清空 MySQL / Redis / Qdrant 数据）
```

`deploy/.env` 仅本地使用，已在 `.gitignore` 中忽略，不要提交。
