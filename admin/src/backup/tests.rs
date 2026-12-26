    use super::*;

    #[test]
    fn dsn_parses_host_port_db_and_decodes_credentials() {
        let d = parse_dsn("mysql://root:p%40ss@127.0.0.1:3306/bee_admin_test").unwrap();
        assert_eq!(d.user, "root");
        assert_eq!(d.password, "p@ss");
        assert_eq!(d.host, "127.0.0.1");
        assert_eq!(d.port, 3306);
        assert_eq!(d.db, "bee_admin_test");
    }

    #[test]
    fn dsn_defaults_port_and_strips_query() {
        let d = parse_dsn("mysql://u:p@db.internal/bee_admin?ssl-mode=DISABLED").unwrap();
        assert_eq!(d.host, "db.internal");
        assert_eq!(d.port, 3306, "没写端口 = 3306");
        assert_eq!(d.db, "bee_admin");
    }

    /// install.sh `urlenc` 的字符集必须全解对 —— 尤其是 `+`：
    /// 表单式解码会把裸 `+` 变成空格，那样口令就错了（用 percent_decode 而非 form_urlencoded）。
    #[test]
    fn percent_decoding_covers_install_sh_charset() {
        let d = parse_dsn("mysql://u%3A1:p%2B%2F%23%3F%26%25%40@h/db").unwrap();
        assert_eq!(d.user, "u:1");
        assert_eq!(d.password, "p+/#?&%@");
        // 裸 + 是字面量 +（install.sh 会把真 + 编成 %2B，但手写 conf 的裸 + 不该变空格）
        assert_eq!(parse_dsn("mysql://u:a+b@h/db").unwrap().password, "a+b");
        // 空口令不是错（MySQL 允许）
        assert_eq!(parse_dsn("mysql://u@h/db").unwrap().password, "");
    }

    /// 凭据解码失败的报错**不能回显凭据**：消息会进 `job_log`，在定时任务页面上展示 ——
    /// 那正是口令所在的位置，只能指到第几个字节。
    #[test]
    fn decode_error_does_not_echo_the_credential() {
        // `%FF` 是非法 UTF-8 字节：口令片段 p%FFss%FFord 全程不能被回显
        let err = parse_dsn("mysql://u:p%FFss%FFord@h/db").err().expect("非法 UTF-8 必须报错");
        assert!(err.contains("字节处不合法"), "要能定位到出错字节: {err}");
        assert!(!err.contains("ss"), "报错不能带凭据片段: {err}");
        assert!(!err.contains("%FF"), "报错不能带凭据片段: {err}");
    }

    #[test]
    fn dsn_rejects_malformed() {
        for bad in [
            "",
            "postgres://u:p@h/db",
            "mysql://127.0.0.1:3306/db",  // 没凭据
            "mysql://u:p@h:notaport/db",  // 端口不是数字
            "mysql://u:p@h",              // 没库名
            "mysql://u:p@h/",             // 空库名
            "mysql://u:p@:3306/db",       // 空主机
        ] {
            assert!(parse_dsn(bad).is_err(), "{bad:?} 必须拒绝");
        }
    }

    #[test]
    fn backup_dir_defaults_under_upload_dir() {
        assert_eq!(backup_dir("uploads", ""), PathBuf::from("uploads/backups"));
        assert_eq!(backup_dir("uploads", "  "), PathBuf::from("uploads/backups"));
        assert_eq!(backup_dir("uploads", "/data/bak"), PathBuf::from("/data/bak"));
    }

    /// 保留策略：只认 backup_*.sql；多出来的删最旧；未超限不动；干扰文件不碰。
    #[test]
    fn prune_keeps_newest_and_ignores_others() {
        let dir = std::env::temp_dir().join(format!("bee_bk_prune_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mk = |n: &str| std::fs::write(dir.join(n), "x").unwrap();
        for i in 1..=5 {
            mk(&format!("backup_2026010{i}_000000.sql"));
        }
        mk("backup_20260106_000000.sql.part"); // 中断残留：不是 .sql，不算也不删
        mk("notes.txt");
        std::fs::create_dir_all(dir.join("backup_20260107_000000.sql")).unwrap(); // 同名目录：不碰

        // 未超限：一个都不删
        assert_eq!(files::prune_matching(&dir, "backup_", ".sql", 7).unwrap(), 0);
        assert_eq!(files::prune_matching(&dir, "backup_", ".sql", 5).unwrap(), 0);
        // 保 3 份：删最旧的 2 份（01、02）
        assert_eq!(files::prune_matching(&dir, "backup_", ".sql", 3).unwrap(), 2);
        assert!(!dir.join("backup_20260101_000000.sql").exists());
        assert!(!dir.join("backup_20260102_000000.sql").exists());
        assert!(dir.join("backup_20260103_000000.sql").exists());
        assert!(dir.join("backup_20260105_000000.sql").exists());
        assert!(dir.join("notes.txt").exists());
        assert!(dir.join("backup_20260106_000000.sql.part").exists());
        // keep=0：清光 .sql（配置层拒绝了 0，这里钉住函数语义：不删非 .sql）
        assert_eq!(files::prune_matching(&dir, "backup_", ".sql", 0).unwrap(), 3);
        assert!(dir.join("notes.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 残留 `.part`：只收超过 24 小时的 `backup_*.sql.part`；新 dump、成品、手工文件、
    /// 其它 `.part` 都不碰。
    #[test]
    fn cleanup_stale_parts_only_removes_old_backup_parts() {
        let dir = std::env::temp_dir().join(format!("bee_bk_parts_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mk = |n: &str| std::fs::write(dir.join(n), "x").unwrap();
        mk("backup_20260106_000000.sql.part"); // 中断残留：超龄 → 删
        mk("backup_20260107_000000.sql.part"); // 进行中的 dump：新 → 留
        mk("backup_20260108_000000.sql"); // 成品
        mk("manual.sql.part"); // 手工文件
        mk("backup_20260109_000000.sql.part.bak"); // 命名不匹配
        let aged =
            std::time::SystemTime::now() - std::time::Duration::from_secs(TEMP_MAX_AGE_SECS + 60);
        for n in [
            "backup_20260106_000000.sql.part",
            "backup_20260108_000000.sql",
            "manual.sql.part",
            "backup_20260109_000000.sql.part.bak",
        ] {
            std::fs::File::options()
                .write(true)
                .open(dir.join(n))
                .unwrap()
                .set_modified(aged)
                .unwrap();
        }

        assert_eq!(files::clean_stale_parts(&dir), 1, "只删超龄的 backup_*.sql.part");
        assert!(!dir.join("backup_20260106_000000.sql.part").exists());
        assert!(dir.join("backup_20260107_000000.sql.part").exists(), "新的 .part 是进行中的 dump");
        assert!(dir.join("backup_20260108_000000.sql").exists());
        assert!(dir.join("manual.sql.part").exists());
        assert!(dir.join("backup_20260109_000000.sql.part.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 超时：到点必须返回错误（调用方据此删 `.part`），且子进程被 kill_on_drop 收掉。
    /// `sleep 5` 配 50ms 超时：正常情况下测试 2 秒内就该返回，不会留 5 秒的尾巴。
    #[tokio::test]
    async fn dump_times_out_and_kills_the_child() {
        let mut cmd = tokio::process::Command::new("sleep");
        cmd.arg("5");
        let start = std::time::Instant::now();
        let err = run_dump(cmd, Duration::from_millis(50)).await.unwrap_err();
        assert!(err.contains("超时"), "超时要给清楚的错误: {err}");
        assert!(start.elapsed() < Duration::from_secs(2), "超时不能拖到子进程自然结束");
    }

    /// spawn 失败（mysql 客户端没装）也是 Err，调用方删 `.part` 后把消息写进 job_log。
    #[tokio::test]
    async fn dump_spawn_failure_is_an_error() {
        let cmd = tokio::process::Command::new("bee-admin-no-such-mysqldump");
        let err = run_dump(cmd, Duration::from_secs(1)).await.unwrap_err();
        assert!(err.contains("mysqldump"), "错误要说清是哪一步失败: {err}");
    }

    /// stderr 尾巴：超长只留结尾；不是按字节切（多字节字符不炸）。
    #[test]
    fn tail_keeps_the_end() {
        assert_eq!(tail("  hi\n"), "hi");
        let long: String = (0..300).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        assert_eq!(tail(&long).chars().count(), 200);
        assert!(tail(&long).ends_with(&long[long.len() - 10..]));
    }


    /// 校验文件：写入后校验通过；内容被改后校验失败并报错。
    #[test]
    fn checksum_detects_corruption() {
        let dir = std::env::temp_dir().join(format!("bee_bk_chk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("backup_20260101_000000.sql");
        std::fs::write(&f, b"hello backup").unwrap();
        let digest = files::write_checksum(&f).unwrap();
        assert_eq!(files::verify_checksum(&f).unwrap(), digest);
        assert!(dir.join("backup_20260101_000000.sql.sha256").exists());
        std::fs::write(&f, b"tampered").unwrap();
        let err = files::verify_checksum(&f).unwrap_err();
        assert!(err.contains("校验失败"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 镜像复制：副本与校验文件齐全、旧份按 keep 清理、源目录与镜像不能相同。
    #[test]
    fn mirror_copy_verifies_and_prunes() {
        let root = std::env::temp_dir().join(format!("bee_bk_mirror_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let src = root.join("src");
        let mirror = root.join("mirror");
        std::fs::create_dir_all(&src).unwrap();
        for name in ["backup_20260101_000000.sql", "backup_20260102_000000.sql"] {
            let p = src.join(name);
            std::fs::write(&p, name.as_bytes()).unwrap();
            files::write_checksum(&p).unwrap();
        }
        let latest = src.join("backup_20260102_000000.sql");
        let removed = files::mirror_copy(&latest, &mirror, "backup_", ".sql", 1).unwrap();
        assert_eq!(removed, 0);
        assert_eq!(files::verify_checksum(&mirror.join("backup_20260102_000000.sql")).unwrap().len(), 64);
        assert!(files::mirror_copy(&latest, &src, "backup_", ".sql", 1).is_err(), "镜像目录不能是源目录");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 备份校验：存在/非空/sha256/年龄；超龄或缺失返回错误；镜像缺文件也报错。
    #[test]
    fn verify_one_checks_freshness_and_mirror() {
        let root = std::env::temp_dir().join(format!("bee_bk_verify_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("bak");
        let mirror = root.join("mirror");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(verify::verify_one(&dir, "", "backup_", ".sql", 3600, "数据库备份").is_err(), "缺失应报错");
        let f = dir.join("backup_20260101_000000.sql");
        std::fs::write(&f, b"dump").unwrap();
        files::write_checksum(&f).unwrap();
        assert!(verify::verify_one(&dir, "", "backup_", ".sql", 3600, "数据库备份").unwrap().contains("校验通过"));
        std::fs::create_dir_all(&mirror).unwrap();
        assert!(verify::verify_one(&dir, mirror.to_str().unwrap(), "backup_", ".sql", 3600, "数据库备份").is_err(), "镜像缺文件应报错");
        files::mirror_copy(&f, &mirror, "backup_", ".sql", 2).unwrap();
        assert!(verify::verify_one(&dir, mirror.to_str().unwrap(), "backup_", ".sql", 3600, "数据库备份").unwrap().contains("镜像一致"));
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(old).unwrap();
        assert!(verify::verify_one(&dir, "", "backup_", ".sql", 3600, "数据库备份").is_err(), "年龄超限应报错");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 上传目录归档：包含普通文件，排除 backups / exports / *.part，并写校验文件。
    #[tokio::test]
    async fn uploads_archive_excludes_backups_exports_and_parts() {
        if std::process::Command::new("tar").arg("--version").output().is_err() {
            return;
        }
        let root = std::env::temp_dir().join(format!("bee_bk_uploads_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let uploads = root.join("uploads");
        let backup_dir = uploads.join("backups");
        std::fs::create_dir_all(uploads.join("raw")).unwrap();
        std::fs::create_dir_all(uploads.join("exports")).unwrap();
        std::fs::create_dir_all(&backup_dir).unwrap();
        std::fs::write(uploads.join("raw/keep.txt"), b"keep").unwrap();
        std::fs::write(uploads.join("raw/half.part"), b"part").unwrap();
        std::fs::write(uploads.join("exports/export.csv"), b"export").unwrap();
        std::fs::write(backup_dir.join("old.sql"), b"backup").unwrap();
        let msg = uploads::archive_uploads(&uploads, &backup_dir, "", 2).await.unwrap();
        assert!(msg.contains("上传目录备份"), "{msg}");
        let archive = files::latest_matching(&backup_dir, "uploads_", ".tar.gz").expect("归档应生成");
        assert_eq!(files::verify_checksum(&archive).unwrap().len(), 64);
        let out = std::process::Command::new("tar").arg("-tzf").arg(&archive).output().unwrap();
        let listing = String::from_utf8_lossy(&out.stdout);
        assert!(listing.contains("./raw/keep.txt"), "{listing}");
        assert!(!listing.contains("exports"), "应排除 exports: {listing}");
        assert!(!listing.contains("backups"), "应排除 backups: {listing}");
        assert!(!listing.contains(".part"), "应排除 .part: {listing}");
        let _ = std::fs::remove_dir_all(&root);
    }
