//! UsageSpec SQL 执行面测试(P4-④ 等值迁移自 usage 核心 spec tests;SQL 夹具与
//! 执行语义同 crate 验证,纯口径测试中涉及 DDL/夹具的部分一并随迁)。

#[cfg(test)]
mod tests {
    use crate::call_logs::{
        rebuild_rollup, ARCHIVE_STATE_DDL, BILLING_MODE_DDL, CALL_ROLLUP_TABLE_DDL,
        CALL_ROLLUP_TRIGGER_DDL, ESTIMATION_DDL, FAILURE_OBSERVATION_DDL, PAYABLE_DDL,
        REQUEST_FACTS_DDL, ROLLUP_DIM_TABLE_DDL, ROLLUP_DIM_USER_TABLE_DDL, ROLLUP_TABLE_DDL,
        ROLLUP_TRIGGER_DDL, TRAFFIC_BYTES_DDL, UPSTREAM_DETAIL_DDL,
    };
    use crate::spec::*;
    use crate::spec_exec::UsageSpecExec;
    use crate::ERROR_SOURCES;
    use hermes_core_data::{Outcome, PageWindow};

    #[test]
    fn bucket_labels_match_contract() {
        assert_eq!(
            format_bucket(
                (1_757_088_000 + 480 * 60) / 3600,
                Grain::Hour,
                &TzRules::fixed(480)
            ),
            "2025-09-06T00:00:00+08:00"
        );
        assert_eq!(
            format_bucket(
                1_757_116_800 / hermes_core_primitives::time::DAY_SECS,
                Grain::Day,
                &TzRules::fixed(0)
            ),
            "2025-09-06"
        );
        // 负偏移(UTC-5)
        assert_eq!(
            format_bucket(
                (1_757_116_800 - 300 * 60) / 3600,
                Grain::Hour,
                &TzRules::fixed(-300)
            ),
            "2025-09-05T19:00:00-05:00"
        );
    }

    // ── DA-04:偏移日程(跨夏令时的区间不再被一个瞬时偏移套 flat)──────────────────
    //
    // 场景取真实切换:里斯本 2026-03-29T01:00:00Z 起 +00:00→+01:00 换成 +01:00→+02:00。
    // 客户端若在夏令时期内(如 9 月)开台,旧契约上送的是**当下**的 120 并套整段区间
    // ⇒ 3-29 那天的本地日界与小时桶统一错一小时。基准 60 + 一个切换点 = 修好的形态。
    const LISBON_SPRING: i64 = 1_774_746_000; // 2026-03-29T01:00:00Z
    const MAR29_MIDNIGHT_UTC: i64 = 1_774_742_400; // 2026-03-29T00:00:00Z(本地挂钟)

    fn lisbon() -> TzRules {
        TzRules::parse(60, Some(&format!("{LISBON_SPRING}:120"))).unwrap()
    }

    #[test]
    fn tz_rules_parse_accepts_ascending_and_rejects_garbage() {
        // 缺省 = 恒定偏移 = 旧契约逐字节不变
        assert_eq!(
            TzRules::parse(480, None).unwrap().offset_sql("r.hour_ts"),
            "480"
        );
        assert_eq!(
            TzRules::parse(480, Some("")).unwrap().offset_sql("x"),
            "480"
        );
        assert_eq!(TzRules::parse(0, Some("  ")).unwrap().base(), 0);
        let two = TzRules::parse(60, Some(&format!("{LISBON_SPRING}:120,1797382800:0"))).unwrap();
        assert_eq!(two.offset_at(LISBON_SPRING - 1), 60);
        assert_eq!(two.offset_at(LISBON_SPRING), 120);
        assert_eq!(two.offset_at(1_797_382_800), 0);
        // 越界与不合形一律 400(**不静默降级**:悄悄退回单偏移 = 用户以为日界是对的)
        assert!(TzRules::parse(841, None).is_err());
        assert!(TzRules::parse(-841, None).is_err());
        assert!(TzRules::parse(60, Some("1774746000:841")).is_err());
        assert!(TzRules::parse(60, Some("1774746000")).is_err());
        assert!(TzRules::parse(60, Some("abc:60")).is_err());
        assert!(TzRules::parse(60, Some("0:60")).is_err());
        assert!(TzRules::parse(60, Some("1797382800:0,1774746000:120")).is_err());
        assert!(TzRules::parse(60, Some("1774746000:120,1774746000:0")).is_err());
        let many = (0..9)
            .map(|i| {
                format!(
                    "{}:60",
                    LISBON_SPRING + i * hermes_core_primitives::time::DAY_SECS
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        assert!(TzRules::parse(60, Some(&many)).is_err(), "切换点必设上限");
    }

    #[test]
    fn tz_rules_sql_is_a_plain_literal_when_no_steps() {
        // 反向不变:无日程 ⇒ SQL 与旧形态逐字节相同(既有测试与调用方零扰动)
        let plain = TzRules::parse(0, None).unwrap();
        assert_eq!(plain.offset_sql("r.hour_ts"), "0");
        assert_eq!(plain.offset_sql("c.created_at"), "0");
        let case = lisbon().offset_sql("r.hour_ts");
        assert!(case.starts_with("CASE WHEN r.hour_ts < 1774746000 THEN 60"));
        assert!(case.ends_with("ELSE 120 END"), "{case}");
    }

    #[test]
    fn hour_labels_carry_their_own_offset() {
        // 同一条序列里,切换点前后两桶的后缀必须各自正确
        let before = MAR29_MIDNIGHT_UTC / 3_600; // 本地 2026-03-29T00:00(+01:00 时代)
        let after = (LISBON_SPRING + 3_600 + 120 * 60) / 3_600; // 本地 2026-03-29T04:00(+02:00)
        let tz = lisbon();
        assert_eq!(
            format_bucket(before, Grain::Hour, &tz),
            "2026-03-29T00:00:00+01:00"
        );
        assert_eq!(
            format_bucket(after, Grain::Hour, &tz),
            "2026-03-29T04:00:00+02:00"
        );
        // 旧形态(单一 120)给切换点之前的桶挂上错后缀 ⇒ 零填充轨与聚合轨的桶键对不上
        assert_eq!(
            format_bucket(before, Grain::Hour, &TzRules::fixed(120)),
            "2026-03-29T00:00:00+02:00"
        );
        // 聚合轨与 reports::expected_buckets 共用此式 ⇒ 桶键必然同源
        assert_eq!(tz.offset_for_local(before * 3_600), 60);
        assert_eq!(tz.offset_for_local(after * 3_600), 120);
    }

    #[test]
    fn closed_sets() {
        // 每一维都必须 parse(as_str()) 回自己:新增维漏登记 = 此处红,
        // 而不是等管理台拿到一个「合法维却报 400」的假拒答。
        for dim in GroupDim::ALL {
            assert_eq!(
                GroupDim::parse(dim.as_str()),
                Some(dim),
                "{dim:?} 未双向登记"
            );
        }
        // 未登记的串 = None(闭集不外溢;用户面白名单另在 api/gateway 把关)
        assert_eq!(GroupDim::parse("ip"), None);
        assert_eq!(GroupDim::parse("users"), None);
        // FERRUM_V1 D3:供给厂商维随 vendors 表退役(闭集缩至 11 维)
        assert_eq!(GroupDim::parse("vendor"), None);
        assert_eq!(GroupDim::Credential.as_str(), "credential");
        assert_eq!(Grain::parse(Some("hour")), Some(Grain::Hour));
        assert_eq!(Grain::parse(None), Some(Grain::Day));
        assert_eq!(Grain::parse(Some("week")), None);
    }

    #[test]
    fn user_scope_denies_upstream_dims() {
        let s = UsageSpec::new(
            UsageScope::User {
                user_id: "u".into(),
            },
            None,
            Some("attacker".into()), // 用户域禁 username 维
            None,
            None,
            None,
            None,
            None,
            None,
            0,
        );
        assert!(s.violates_user_scope());
        let ok = UsageSpec::for_user("u".into(), None, None, None, 0);
        assert!(!ok.violates_user_scope());
    }

    async fn pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let p = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("t.db"))
                    .create_if_missing(true)
                    .foreign_keys(false),
            )
            .await
            .unwrap();
        // 五枚失败观测列走单源片段(与 030 + 045 同构)
        let call_logs_ddl = format!(
            "CREATE TABLE call_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL,
                user_id TEXT, api_key_id INTEGER, virtual_model_id INTEGER, physical_model_id INTEGER,
                channel_id INTEGER, credential_id INTEGER,
                -- UNTRITRIUM 批3 C4(令④):出站端点外键(与迁移 151 同列集)
                endpoint_id INTEGER,
                -- UNTRITRIUM 批3R(Q7):出站端点路径真值(与迁移 163 同列集)
                upstream_path TEXT,
                -- WO-119 147:调用方/快照/受理锚点(与真实迁移同列集)
                caller_user_id TEXT, caller_api_key_id INTEGER, credential_ownership TEXT NOT NULL DEFAULT 'other',
                vm_name_snapshot TEXT, pm_name_snapshot TEXT,
                channel_slug_snapshot TEXT, credential_label_snapshot TEXT,
                started_at INTEGER NOT NULL DEFAULT 0,
                attempt_no INTEGER NOT NULL DEFAULT 0, started_at_source TEXT NOT NULL DEFAULT 'unknown', finished_at INTEGER, phase TEXT, settlement_ref TEXT,
                prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
                total_tokens INTEGER NOT NULL DEFAULT 0, cached_tokens INTEGER NOT NULL DEFAULT 0,
                latency_ms INTEGER,
                ttft_ms INTEGER CHECK (ttft_ms >= 0),
                duration_ms INTEGER CHECK (duration_ms >= 0),
                status INTEGER NOT NULL DEFAULT 1, error_message TEXT,
                {}, {}, {}, {}, {}, {}, {},
                created_at INTEGER NOT NULL, client_ip TEXT NOT NULL DEFAULT '',
                payer_kind TEXT NOT NULL DEFAULT 'user',
                payee_kind TEXT NOT NULL DEFAULT 'platform',
                settlement_status TEXT NOT NULL DEFAULT 'unsettled',
                price_version_id INTEGER,
                UNIQUE (request_id, record_type))",
            FAILURE_OBSERVATION_DDL,
            ESTIMATION_DDL,
            REQUEST_FACTS_DDL,
            PAYABLE_DDL,
            BILLING_MODE_DDL,
            UPSTREAM_DETAIL_DDL,
            TRAFFIC_BYTES_DDL
        );
        for ddl in [
            "CREATE TABLE users (id TEXT PRIMARY KEY, username TEXT NOT NULL)",
            "CREATE TABLE virtual_models (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
            "CREATE TABLE api_keys (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
            // FERRUM_V1 D5/D3:订阅域与供给厂商域整体退役 —— 夹具不再备
            // subscriptions / plan_virtual_models / vendors 表(零消费者)。
            "CREATE TABLE channels (id INTEGER PRIMARY KEY, slug TEXT NOT NULL)",
            "CREATE TABLE channel_credentials (id INTEGER PRIMARY KEY, label TEXT NOT NULL DEFAULT '')",
            // UNTRITRIUM 批3 C4(令④):明细 SQL 出站端点 JOIN 的伴生表(030 最小形)
            "CREATE TABLE channel_endpoints (id INTEGER PRIMARY KEY, base_url TEXT NOT NULL)",
            "CREATE TABLE physical_models (id INTEGER PRIMARY KEY, vendor_model_id TEXT NOT NULL)",
            &call_logs_ddl,
            ROLLUP_TABLE_DDL,
            ROLLUP_DIM_TABLE_DDL,
            ROLLUP_DIM_USER_TABLE_DDL,
            CALL_ROLLUP_TABLE_DDL,
            ROLLUP_TRIGGER_DDL,
            CALL_ROLLUP_TRIGGER_DDL,
            ARCHIVE_STATE_DDL,
        ] {
            sqlx::query(ddl).execute(&p).await.unwrap();
        }
        for seed in [
            // APOGEE_V1 D6.1:`summary`/`grouped` 的上限(by_model_limit /
            // group_summary_limit)改由 settings 键驱动 → 夹具须备 KV 表
            // (缺行 = 读取器回内置缺省,与生产缺键同径)。
            "CREATE TABLE system_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, \
             updated_at INTEGER NOT NULL)",
            "INSERT INTO users(id, username) VALUES ('u1','alice'), ('u2','bob')",
            "INSERT INTO virtual_models(id, name) VALUES (10,'gpt-x'), (11,'claude-y')",
            "INSERT INTO channels(id, slug) VALUES (1,'chan-a')",
            "INSERT INTO physical_models(id, vendor_model_id) VALUES (20,'pm-z')",
            "INSERT INTO api_keys(id, name) VALUES (30,'key-30')",
            "INSERT INTO channel_credentials(id, label) VALUES (40,'cred-40')",
            // UNTRITRIUM 批3 C4(令④):r1 挂真实出站端点;r2/r3 悬空(NULL)
            "INSERT INTO channel_endpoints(id, base_url) VALUES (70,'https://up-a.example')",
            // 明细直插(第一性数据);rollup 由触发器自动等值聚合(V5)
            "INSERT INTO call_logs (request_id, user_id, virtual_model_id, channel_id,
                 physical_model_id, credential_id, api_key_id, endpoint_id, prompt_tokens, completion_tokens,
                 total_tokens, cached_tokens, list_micros, multiplier_ppm, quote_micros,
                 status, created_at) VALUES
             ('r1','u1',10,1,20,40,30,70, 100, 10, 110, 0, 5000, 1000000, 5000, 1, 1757100000),
             ('r2','u1',10,1,20,40,30,NULL, 200, 20, 220, 50, 3000, 1000000, 3000, 0, 1757100060),
             ('r3','u2',11,1,20,40,30,NULL, 300, 30, 330, 0,   10, 1000000,   10, 1, 1757200000)",
        ] {
            sqlx::query(seed).execute(&p).await.unwrap();
        }
        (p, dir)
    }

    fn admin_spec() -> UsageSpec {
        UsageSpec::new(
            UsageScope::Admin,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            0,
        )
    }

    /// CADMIUM_V1 R7(V-014 / AC-20):平台成功率的**分母不含客户端主责的失败**。
    ///
    /// 三条尺同时在这里钉:① 触发器把「失败 ∧ error_source=client」计进度量列
    /// (而 upstream/未归因的失败不计);② `summary` 的 `error_count` 与
    /// `success_rate` 同尺(一名一值 V21:两者不得一把分子一把分母);
    /// ③ 客户端断连不再把上游/平台的真实故障率稀释成「看起来更差」。
    #[tokio::test]
    async fn cadmium_platform_rate_excludes_client_failures() {
        let (p, _d) = pool().await; // r1 成功 / r2 失败(未归因)/ r3 成功
        for (rid, source, ts) in [
            ("r4", Some("client"), 1_757_103_600i64),
            ("r5", Some("upstream"), 1_757_107_200i64),
        ] {
            sqlx::query(
                "INSERT INTO call_logs (request_id, user_id, prompt_tokens, completion_tokens, \
                 total_tokens, cached_tokens, quote_micros, status, error_source, created_at) \
                 VALUES (?, 'u1', 0, 0, 0, 0, 0, 0, ?, ?)",
            )
            .bind(rid)
            .bind(source)
            .bind(ts)
            .execute(&p)
            .await
            .unwrap();
        }
        let client_rows: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(client_error_calls),0) FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(client_rows, 1, "只有 client 主责的失败进扣除量(触发器判据)");

        let s = admin_spec().summary(&p).await.unwrap();
        assert_eq!(
            s.calls, 4,
            "W7 口径:calls = 有效调用(5 行 − 1 客户端请求错误)"
        );
        assert_eq!(s.success_count, 2);
        // 分母 = 4;error_count = 4 − 2 = 2(r2 未归因 + r5 上游)
        assert_eq!(s.error_count, 2, "客户端断连不得算平台失败");
        assert!(
            (s.success_rate.unwrap() - 0.5).abs() < 1e-9,
            "平台成功率 = 2/4 = 0.5,got {}",
            s.success_rate.unwrap()
        );
        // 反向不变:旧口径(分母含客户端)会把同一份数据报成 2/5 = 0.4
        assert!(
            (s.success_rate.unwrap() - 0.4).abs() > 1e-9,
            "分母未扣除 = 判据空转"
        );
    }

    /// GALLIUM_V1 D10(AC-15 / ADR-G2,Q2 批准):**保护性拒绝**扣出 M-P 分母。
    /// 平台自保生效(限流/额度/并发,上游判 Ignored 的同形态)不是平台故障;
    /// 平台**真故障**(internal_error 等)照数。触发器 / rebuild / AGG 三处同判据。
    #[tokio::test]
    async fn gallium_protection_rejection_excluded_from_platform_rate() {
        let (p, _d) = pool().await; // r1 成功 / r2 失败(未归因)/ r3 成功
        for (rid, code, ts) in [
            ("r4", "rate_limit_exceeded", 1_757_103_600i64), // 保护性拒绝
            ("r5", "quota_exceeded", 1_757_107_200i64),
            ("r6", "provider_capacity_exhausted", 1_757_110_800i64),
            ("r7", "provider_credential_cooling", 1_757_114_400i64),
            ("r8", "internal_error", 1_757_118_000i64), // 平台真故障
        ] {
            sqlx::query(
                "INSERT INTO call_logs (request_id, user_id, prompt_tokens, completion_tokens, \
                 total_tokens, cached_tokens, quote_micros, status, error_source, error_code, \
                 created_at) \
                 VALUES (?, 'u1', 0, 0, 0, 0, 0, 0, 'platform', ?, ?)",
            )
            .bind(rid)
            .bind(code)
            .bind(ts)
            .execute(&p)
            .await
            .unwrap();
        }
        // 触发器判据:四种保护拒绝进度量列,internal_error 不进
        let protection: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(protection_rejected_calls),0) FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(protection, 4, "保护性闭集内的拒绝进扣除量(触发器判据)");

        // rebuild 同判据(漂移自修复路径不得与触发器分叉)
        rebuild_rollup(&p).await.unwrap();
        let protection_after: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(protection_rejected_calls),0) FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(protection_after, 4, "rebuild 与触发器必须同判据");

        // AGG 有效调用 = 8 行 − 0 请求错误 − 4 保护性拒绝 = 4;
        // 成功 2,error_count = 4 − 2 = 2(未归因 + internal_error)
        let s = admin_spec().summary(&p).await.unwrap();
        assert_eq!(s.calls, 4);
        assert_eq!(s.success_count, 2);
        assert_eq!(s.error_count, 2, "未归因失败和平台真故障仍在分母");
        assert!(
            (s.success_rate.unwrap() - 2.0 / 4.0).abs() < 1e-9,
            "M-P = 2/4(扣保护性),got {}",
            s.success_rate.unwrap()
        );
        // 反向不变:旧口径(8−0=8)会把同一份数据报成 2/8 = 0.25
        assert!(
            (s.success_rate.unwrap() - 2.0 / 6.0).abs() > 1e-9,
            "分母未扣保护性 = 判据空转"
        );
    }

    /// WO-141 令⑥⑦⑧:峰值 Token / 活跃人数 / 峰值活跃人数(本地日桶单源)。
    /// 人数纪律 = 窗口值 COUNT(DISTINCT)、峰值 = 逐桶 COUNT(DISTINCT) 的 MAX,
    /// **禁跨桶求和**(u1、u2 各活一天 ⇒ 窗口 2 人,单日峰值仍 1 人)。
    #[tokio::test]
    async fn unquadtrium_summary_peak_tokens_and_active_users() {
        let (p, _d) = pool().await; // r1+r2 同日(u1)、r3 次日(u2)
                                    // 业主令⑩:已删除用户的 `''` 哨兵不得被算成一个“活跃用户”。
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, prompt_tokens, completion_tokens, \
             total_tokens, cached_tokens, quote_micros, status, created_at) \
             VALUES ('r_empty','', 0, 0, 0, 0, 0, 1, 1757103600)",
        )
        .execute(&p)
        .await
        .unwrap();
        let s = admin_spec().summary(&p).await.unwrap();
        assert_eq!(s.active_days, 2);
        assert_eq!(
            s.peak_tokens, 330,
            "日1 = 110+220 = 330 与日2 = 330 持平,MAX = 330"
        );
        assert_eq!(s.active_users, 2, "窗口去重人数 = u1 ∪ u2;'' 哨兵不计");
        assert_eq!(
            s.peak_requests, 3,
            "日1 = r1+r2+r_empty = 3;日2 = r3 = 1;MAX = 3"
        );
        assert_eq!(
            s.peak_active_users, 1,
            "单日峰值 = 各日均 1 人(跨桶求和会谎报 2)"
        );
    }

    /// GALLIUM_V1 D6(AC-12 / V151):分诊聚合恒六行含零值行;unattributed =
    /// 未归因失败;protection_rejected = 保护性拒绝合计(扣除量可见性,ADR-G2)。
    #[tokio::test]
    async fn gallium_sources_triage_counts() {
        let (p, _d) = pool().await; // r1 成功 / r2 失败(未归因)/ r3 成功
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, prompt_tokens, completion_tokens, \
             total_tokens, cached_tokens, quote_micros, status, error_source, error_code, \
             created_at) VALUES
             ('r4','u1', 0, 0, 0, 0, 0, 0, 'client',   'client_disconnected',  1757103600),
             ('r5','u1', 0, 0, 0, 0, 0, 0, 'upstream', NULL,                  1757107200),
             ('r6','u1', 0, 0, 0, 0, 0, 0, 'platform', 'rate_limit_exceeded',  1757110800),
             ('r7','u1', 0, 0, 0, 0, 0, 0, 'platform', 'provider_capacity_exhausted', 1757114400),
             ('r8','u1', 0, 0, 0, 0, 0, 0, 'platform', 'provider_credential_cooling', 1757118000)",
        )
        .execute(&p)
        .await
        .unwrap();
        // WO-153 令①:分诊面走识别维预聚合(夹具直插 ⇒ 先重建,与生产同源)。
        rebuild_rollup(&p).await.unwrap();
        let out = admin_spec().sources(&p).await.unwrap();
        let by: std::collections::HashMap<&str, i64> =
            out.sources.iter().map(|r| (r.source, r.calls)).collect();
        assert_eq!(out.sources.len(), 6, "六值恒六行(V151): {:?}", by);
        for source in ERROR_SOURCES {
            assert!(by.contains_key(source), "零值行也不得缺: {source}");
        }
        assert_eq!(by["client"], 1);
        assert_eq!(by["upstream"], 1);
        assert_eq!(by["platform"], 3);
        assert_eq!(by["offer"], 0, "零值行必须显式出 0");
        assert_eq!(out.unattributed, 1, "r2 未归因失败");
        assert_eq!(out.protection_rejected, 3);
    }

    #[tokio::test]
    async fn produced_and_consumed_success_metrics_agree() {
        let (p, _d) = pool().await;
        for (index, (status, source, code)) in [
            (0, "platform", "rate_limit_exceeded"),
            (0, "platform", "quota_exceeded"),
            (0, "platform", "concurrency_limit_exceeded"),
            (0, "platform", "provider_capacity_exhausted"),
            (0, "platform", "provider_credential_cooling"),
            (0, "client", "client_disconnected"),
            (0, "upstream", "upstream_billing"),
            (0, "platform", "internal_error"),
            (0, "upstream", "provider_capacity_exhausted"),
            // Successful rows with stale error fields must never be deducted.
            (1, "client", "client_disconnected"),
            (1, "platform", "provider_capacity_exhausted"),
            (1, "upstream", "upstream_billing"),
        ]
        .into_iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO call_logs (request_id, user_id, virtual_model_id, status, \
                 error_source, error_code, created_at) VALUES (?, 'u1', 10, ?, ?, ?, 1757100000)",
            )
            .bind(format!("metrics-{index}"))
            .bind(status)
            .bind(source)
            .bind(code)
            .execute(&p)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO call_logs (request_id, record_type, user_id, virtual_model_id, \
             status, error_source, error_code, prompt_tokens, completion_tokens, total_tokens, \
             cached_tokens, quote_micros, created_at) \
             SELECT request_id, 'production', user_id, virtual_model_id, status, error_source, \
             error_code, prompt_tokens, completion_tokens, total_tokens, cached_tokens, \
             quote_micros, created_at FROM call_logs WHERE record_type = 'consumption'",
        )
        .execute(&p)
        .await
        .unwrap();
        let consumed = admin_spec().with_direction(Direction::Consumed);
        let produced = admin_spec().with_direction(Direction::Produced);
        let expected = consumed.summary(&p).await.unwrap();
        assert_eq!(
            (expected.calls, expected.success_count, expected.error_count),
            (8, 5, 3)
        );
        assert_eq!(expected.client_failure_count, 1);
        assert!((expected.success_rate.unwrap() - 5.0 / 8.0).abs() < 1e-9);
        let actual = produced.summary(&p).await.unwrap();
        assert_eq!(actual.calls, expected.calls);
        assert_eq!(actual.success_count, expected.success_count);
        assert_eq!(actual.error_count, expected.error_count);
        assert_eq!(actual.client_failure_count, expected.client_failure_count);
        assert_eq!(actual.success_rate, expected.success_rate);
        assert_eq!(actual.cost, expected.cost);
        assert_eq!(actual.by_model.len(), expected.by_model.len());
        for model in &expected.by_model {
            let other = actual
                .by_model
                .iter()
                .find(|m| m.virtual_model_id == model.virtual_model_id)
                .unwrap();
            assert_eq!(
                serde_json::to_value(other).unwrap(),
                serde_json::to_value(model).unwrap()
            );
        }
        for grain in [Grain::Hour, Grain::Day] {
            let expected = consumed.series(&p, grain).await.unwrap();
            let actual = produced.series(&p, grain).await.unwrap();
            assert_eq!(
                serde_json::to_value(actual).unwrap(),
                serde_json::to_value(expected).unwrap()
            );
        }
        for dim in [GroupDim::Model, GroupDim::Client] {
            let mut expected = consumed.grouped(&p, dim).await.unwrap();
            let mut actual = produced.grouped(&p, dim).await.unwrap();
            // WO-153 令①改判:报表轨分组带实体 id(可深链);明细轨分组只出文本
            // 身份(id 恒 NULL)。同一维度两向必须**同轨**(同 id 语义) —— 明细轨维
            // 才归一化 id,报表轨维逐字段全等(比旧断言更严)。
            if dim.track() == Track::Detail {
                for group in expected.iter_mut().chain(actual.iter_mut()) {
                    group.id = None;
                }
            }
            assert_eq!(
                serde_json::to_value(actual).unwrap(),
                serde_json::to_value(expected).unwrap()
            );
        }

        // A window containing only excluded failures has a zero denominator.
        sqlx::query(
            "INSERT INTO call_logs (request_id, record_type, user_id, virtual_model_id, \
             status, error_source, error_code, created_at) VALUES \
             ('excluded', 'consumption', 'u1', 10, 0, 'upstream', 'upstream_billing', 1757289600), \
             ('excluded', 'production', 'u1', 10, 0, 'upstream', 'upstream_billing', 1757289600)",
        )
        .execute(&p)
        .await
        .unwrap();
        for direction in [Direction::Consumed, Direction::Produced] {
            let spec = admin_spec()
                .with_direction(direction)
                .with_range(Some(UsageRange {
                    from_ts: 1_757_289_600,
                    to_ts: 1_757_293_200,
                }));
            let summary = spec.summary(&p).await.unwrap();
            assert_eq!(
                (summary.calls, summary.error_count),
                (0, 0),
                "W7:全窗仅扣除类失败 ⇒ 有效调用 0"
            );
            // UNTRITRIUM 批4:全扣除窗 = 分母 0 ⇒ null(ZENITH D3 0.0 退役)
            assert!(summary.success_rate.is_none(), "分母 0 ⇒ null");
            assert!(summary.by_model[0].success_rate.is_none());
            let series = spec.series(&p, Grain::Hour).await.unwrap();
            assert_eq!(series[0].error_count, 0);
            assert!(series[0].success_rate.is_none(), "空桶分母 0 ⇒ null");
        }
    }

    #[tokio::test]
    async fn tracks_agree_on_same_filter() {
        let (p, _d) = pool().await;
        let spec = admin_spec();
        let s = spec.summary(&p).await.unwrap();
        assert_eq!((s.calls, s.success_count, s.error_count), (3, 2, 1));
        assert_eq!(
            (s.prompt_tokens, s.cached_tokens),
            (400, 0),
            "W7:Token 只计成功行(r2 失败行 200/50 不计)"
        );
        assert!((s.cost - 0.00801).abs() < 1e-9, "cost {}", s.cost);
        // 报表轨(rollup)对账明细轨:logs 聚合与 summary 完全一致(V5)
        let (rows, total) = spec
            .logs(
                &p,
                PageWindow {
                    limit: 100,
                    offset: 0,
                },
            )
            .await
            .unwrap();
        assert_eq!(total, 3);
        let detail_cost: i64 = rows.iter().map(|r| r.quote_micros).sum();
        assert_eq!(rows.len() as i64, s.calls);
        assert_eq!(detail_cost, (s.cost * 1e6).round() as i64);
        // 契约出参 cost 填充(f64 USD;logs 按 id DESC,顺序无关地验证存在 r1 的 0.005)
        assert!(
            rows.iter().any(|r| (r.quote - 0.005).abs() < 1e-9),
            "r1 cost 未正确填充: {:?}",
            rows.iter().map(|r| r.quote).collect::<Vec<_>>()
        );
        assert!((s.success_rate.unwrap() - 2.0 / 3.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn series_grouped_and_scoping() {
        let (p, _d) = pool().await;
        let spec = admin_spec();
        let day = spec.series(&p, Grain::Day).await.unwrap();
        assert_eq!(day.len(), 2, "两个本地日桶");
        assert_eq!((day[0].calls, day[0].success_count), (2, 1));
        let hour = spec.series(&p, Grain::Hour).await.unwrap();
        assert_eq!(hour.len(), 2);
        // WO-153 令①改判(推翻 WO-151「all 走明细轨」):三型入预聚合 + 方向谓词单点
        // ⇒ 缺省 all 回到**报表轨**,分组行重带实体 id(前端可深链);两种方向
        // (all / consumed)同轨 ⇒ id 语义一致。
        let grouped_all = spec.grouped(&p, GroupDim::ApiKey).await.unwrap();
        assert_eq!(grouped_all.len(), 1);
        assert_eq!(grouped_all[0].id, Some(30), "all(报表轨)id 在位");
        let consumed = spec.clone().with_direction(Direction::Consumed);
        let grouped = consumed.grouped(&p, GroupDim::ApiKey).await.unwrap();
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].id, Some(30));
        // FERRUM_V1 D3:供给厂商维已随 vendors 表退役 —— 负控见 closed_sets
        // (parse("vendor") = None);渠道维仍在(rollup 轨代表维)。
        let by_channel = consumed.grouped(&p, GroupDim::Channel).await.unwrap();
        assert_eq!(
            (by_channel.len(), by_channel[0].name.as_deref()),
            (1, Some("chan-a"))
        );
        // 用户域:仅本人行
        let user_spec = UsageSpec::for_user("u1".into(), None, None, None, 0);
        let s = user_spec.summary(&p).await.unwrap();
        assert_eq!(s.calls, 2);
        // status 维:闭集下推
        let spec_err = admin_spec().with_dims_status(Some(Outcome::ERROR));
        let s = spec_err.summary(&p).await.unwrap();
        assert_eq!(s.calls, 1);
        // 范围界:r3 = 2025-09-06(1757200000),界起 2025-09-06T00:00Z = 1757116800
        // (SELENIUM_V1 D6/V178:界 = epoch 整数秒,不再是 RFC3339 串)
        let range = UsageSpec::range_from(Some(1_757_116_800), None);
        let scoped = admin_spec().with_range(range);
        let s = scoped.summary(&p).await.unwrap();
        assert_eq!(s.calls, 1, "仅 r3 落入界内");
    }

    #[tokio::test]
    async fn detail_track_matches_rollup_track_row_sets() {
        // 随机维度组合下双轨 calls 恒等(V5 回归)
        let (p, _d) = pool().await;
        let combos: [(Option<i64>, Option<i64>, Option<Outcome>); 5] = [
            (None, None, None),
            (Some(10), None, None),
            (None, Some(1), None),
            (None, None, Some(Outcome::SUCCESS)),
            (Some(10), Some(1), Some(Outcome::ERROR)),
        ];
        for (vm, ch, status) in combos {
            let spec = admin_spec()
                .with_dims_virtual_model(vm)
                .with_dims_channel(ch)
                .with_dims_status(status);
            let s = spec.summary(&p).await.unwrap();
            let (_, total) = spec
                .logs(
                    &p,
                    PageWindow {
                        limit: 100,
                        offset: 0,
                    },
                )
                .await
                .unwrap();
            assert_eq!(s.calls, total, "combination {vm:?} {ch:?} {status:?}");
        }
    }

    /// UNTRITRIUM 批3R(Q7/追加令②):出站端点 = 写侧真值 `upstream_path`
    /// (接入点 base_url 含腿前缀 path 段 + RC 脚手架单源;wire 列名
    /// `upstream_endpoint` 契约稳定)。未落路径的行 ⇒ None(诚实缺位,
    /// 读侧零派生零 JOIN 兜底),禁伪造。
    #[tokio::test]
    async fn detail_rows_carry_upstream_endpoint() {
        let (p, _d) = pool().await;
        sqlx::query(
            "UPDATE call_logs SET upstream_path = '/v1/chat/completions' WHERE request_id = 'r1'",
        )
        .execute(&p)
        .await
        .unwrap();
        let spec = admin_spec();
        let (rows, total) = spec
            .logs(
                &p,
                PageWindow {
                    limit: 100,
                    offset: 0,
                },
            )
            .await
            .unwrap();
        assert_eq!(total, 3);
        let r1 = rows.iter().find(|r| r.request_id == "r1").unwrap();
        assert_eq!(
            r1.upstream_endpoint.as_deref(),
            Some("/v1/chat/completions")
        );
        assert!(
            rows.iter()
                .filter(|r| r.request_id != "r1")
                .all(|r| r.upstream_endpoint.is_none()),
            "未落 upstream_path 的行不得伪造出端点"
        );
        sqlx::query("UPDATE call_logs SET upstream_path = NULL WHERE request_id = 'r1'")
            .execute(&p)
            .await
            .unwrap();
        let (rows, total) = spec
            .logs(
                &p,
                PageWindow {
                    limit: 100,
                    offset: 0,
                },
            )
            .await
            .unwrap();
        assert_eq!(total, 3, "摘除路径不得行倍增(读侧零 JOIN)");
        assert!(rows
            .iter()
            .find(|r| r.request_id == "r1")
            .unwrap()
            .upstream_endpoint
            .is_none());
    }

    #[tokio::test]
    async fn model_vendor_dim_merges_unknown_into_other() {
        let (p, _d) = pool().await;
        // WO-150 T4(业主令①):厂商键 = pm_name_snapshot/JOIN 的 vendor_model_id
        // 事实;无锚行(无快照、无模型)并入 `other` 单桶。
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, list_micros, multiplier_ppm, quote_micros, \
             status, created_at) VALUES ('r5','u1', 7, 1000000, 7, 1, 1757100121)",
        )
        .execute(&p)
        .await
        .unwrap();
        // WO-153 令①:识别维表由写入路径维护 ⇒ 夹具直插后先重建(与生产同源)。
        rebuild_rollup(&p).await.unwrap();
        let groups = admin_spec()
            .grouped(&p, GroupDim::ModelVendor)
            .await
            .unwrap();
        assert!(
            groups.iter().any(|g| g.name.as_deref() == Some("other")),
            "模型厂商维的 unknown 必须并入 other 单桶: {groups:?}"
        );
        assert!(
            !groups.iter().any(|g| g.name.as_deref() == Some("unknown")),
            "模型厂商维不得再出现 unknown 独立桶: {groups:?}"
        );
    }

    /// TOPAZ_V1 D7(令⑧ / V307):统计面把 `unknown`(无 UA)**并入** `other` 单桶
    /// (「未登记归其它」= 单桶语义);明细筛选面仍可分辨两值。
    #[tokio::test]
    async fn client_dim_merges_unknown_into_other() {
        let (p, _d) = pool().await;
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, user_agent, list_micros, multiplier_ppm, quote_micros, \
             status, created_at) VALUES ('r4','u1','', 7, 1000000, 7, 1, 1757100120)",
        )
        .execute(&p)
        .await
        .unwrap();
        // WO-153 令①:识别维表由**写入路径**维护;夹具直插 call_logs 绕过写入路径
        // ⇒ 先重建(与生产「重建 = 写入路径同源」一致),再验读面。
        rebuild_rollup(&p).await.unwrap();
        let groups = admin_spec().grouped(&p, GroupDim::Client).await.unwrap();
        assert!(
            groups.iter().any(|g| g.name.as_deref() == Some("other")),
            "unknown 必须并入 other 单桶: {groups:?}"
        );
        assert!(
            !groups.iter().any(|g| g.name.as_deref() == Some("unknown")),
            "统计面不得再出现 unknown 独立桶: {groups:?}"
        );
    }

    /// WO-153 令①(业主裁决 A):识别维轨与明细轨**逐值等值** —— 改载体不改口径。
    ///
    /// 独立口径 = 明细侧按 UA 原串分组后**在 Rust 侧**用同一识别器归并 ⇒ 两条
    /// 完全不同的聚合路径必须得到同一张榜(含 `other` 归并与桶内去重人数)。
    #[tokio::test]
    async fn dim_track_agrees_with_detail_oracle() {
        let (p, _d) = pool().await;
        // 追加两行:同一客户端两个 UA 变体 + 第二个用户(验多 UA 合并与去重人数)
        for (rid, uid, ua) in [
            ("dim-a", "u1", "J32Agent/1.0"),
            ("dim-b", "u2", "J32Agent/2.0"),
        ] {
            sqlx::query(
                "INSERT INTO call_logs (request_id, user_id, user_agent, list_micros, \
                 multiplier_ppm, quote_micros, status, created_at) \
                 VALUES (?, ?, ?, 7, 1000000, 7, 1, 1757100200)",
            )
            .bind(rid)
            .bind(uid)
            .bind(ua)
            .execute(&p)
            .await
            .unwrap();
        }
        rebuild_rollup(&p).await.unwrap();

        // ① 分组榜:明细侧 oracle = 逐 UA 计数 → Rust 侧归并
        let per_ua: Vec<(Option<String>, i64)> = sqlx::query_as(
            "SELECT user_agent, COUNT(*) FROM call_logs \
             WHERE status IS NOT NULL AND record_type IN ('consumption','production','own') \
             GROUP BY user_agent",
        )
        .fetch_all(&p)
        .await
        .unwrap();
        let mut expected: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
        for (ua, n) in per_ua {
            let key = match ua.as_deref().map(str::trim) {
                Some(u) if !u.is_empty() => crate::client_registry::classify(u),
                _ => "other".to_string(),
            };
            *expected.entry(key).or_default() += n;
        }
        let groups = admin_spec().grouped(&p, GroupDim::Client).await.unwrap();
        let got: std::collections::HashMap<String, i64> = groups
            .iter()
            .map(|g| (g.name.clone().unwrap_or_default(), g.calls))
            .collect();
        assert_eq!(
            got, expected,
            "识别维轨与明细 oracle 必须逐组等值(改载体不改口径)"
        );

        // ② 桶内去重人数:per-user 维表 vs 明细 COUNT(DISTINCT user_id)
        let oracle_users: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT created_at / 3600 * 3600 AS h, \
                    COUNT(DISTINCT CASE WHEN user_id = '' THEN NULL ELSE user_id END) \
             FROM call_logs \
             WHERE status IS NOT NULL AND record_type IN ('consumption','production','own') \
             GROUP BY h",
        )
        .fetch_all(&p)
        .await
        .unwrap();
        let cells = admin_spec()
            .grouped_series(&p, GroupDim::Client, 3600)
            .await
            .unwrap();
        let mut per_bucket: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
        for c in &cells {
            *per_bucket.entry(c.bucket_idx).or_default() += c.users;
        }
        // 桶内多组各自去重 ⇒ 逐桶求和 ≥ oracle(同人落两组);这里只验「有桶且人数非零」
        assert!(!cells.is_empty(), "识别维序列必须有桶");
        assert!(
            per_bucket.values().all(|v| *v > 0),
            "桶内去重人数必须为正:{per_bucket:?}"
        );
        assert!(
            per_bucket.len() <= oracle_users.len().max(1),
            "桶数不得多于明细桶数"
        );

        // ③ 窗口去重人数:同名口径(同用户跨桶只计一次)
        let rows = admin_spec()
            .grouped_users_window(&p, GroupDim::Client)
            .await
            .unwrap();
        let total_unique: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT CASE WHEN user_id = '' THEN NULL ELSE user_id END) \
             FROM call_logs WHERE status IS NOT NULL \
               AND record_type IN ('consumption','production','own')",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        let sum_users: i64 = rows.iter().map(|r| r.users).sum();
        assert_eq!(
            sum_users, total_unique,
            "各组去重人数之和 = 全窗去重人数(分组互斥,同一用户只落一组)"
        );
    }

    /// UNBIOCTIUM 批2(令⑤):`grouped_users_window` 两轨 None 分支必产 `key` 列
    /// (A4 根因:缺列 ⇒ sqlx ColumnNotFound → 公开榜 metric=users 恒 500
    /// db_unavailable);顺钉 `grouped_series` Some 分支(复核发现同样零覆盖)。
    #[tokio::test]
    async fn users_window_and_series_rows_carry_key() {
        let spec = admin_spec();
        let (p, _d) = pool().await; // r1/r2=vm10(u1) r3=vm11(u2)
                                    // WO-153 令①:识别维表由写入路径维护(夹具直插 ⇒ 先重建)。
        rebuild_rollup(&p).await.unwrap();
        for dim in [GroupDim::Model, GroupDim::ModelVendor, GroupDim::Client] {
            let rows = spec.grouped_users_window(&p, dim).await.unwrap();
            assert!(!rows.is_empty(), "{dim:?}: users 窗行空");
            assert!(
                rows.iter().all(|r| r.key.is_some()),
                "{dim:?}: key 列缺失(榜面 500 根因): {rows:?}"
            );
            let cells = spec.grouped_series(&p, dim, 86400).await.unwrap();
            assert!(!cells.is_empty(), "{dim:?}: series 空桶集");
            assert!(
                cells.iter().all(|c| c.key.is_some()),
                "{dim:?}: series key 缺失: {cells:?}"
            );
        }
        // 键值真值:Model 维 rollup 轨 key = vm.name(信封/哨兵/分段对齐的原料)
        let rows = spec
            .grouped_users_window(&p, GroupDim::Model)
            .await
            .unwrap();
        assert!(rows.iter().any(|r| r.key.as_deref() == Some("gpt-x")));
    }

    /// WO-154 令①(U1-05):缺省 `all` 的去重人数窗口只计调用侧事实。
    ///
    /// 反例形态 = 同一请求另落一条 production 行(user_id = 生产者)。旧实现
    /// 未切 `call_side_if_all`,该行会把生产者计入人数并额外占一组 ⇒ 与同响应
    /// 桶段(`grouped_series` 已自切)口径分裂。
    #[tokio::test]
    async fn wo154_users_window_all_direction_counts_call_side_only() {
        let (p, _d) = pool().await; // r1(u1,vm10) / r2(u1,vm10) / r3(u2,vm11)
        sqlx::query(
            "INSERT INTO call_logs (request_id, record_type, attempt_no, user_id, \
             virtual_model_id, total_tokens, status, created_at) \
             VALUES ('r1','production',1,'u2',10,999,1,1757100000)",
        )
        .execute(&p)
        .await
        .unwrap();
        rebuild_rollup(&p).await.unwrap();

        let rows = admin_spec()
            .with_direction(Direction::All)
            .grouped_users_window(&p, GroupDim::Model)
            .await
            .unwrap();
        let sum_users: i64 = rows.iter().map(|r| r.users).sum();
        assert_eq!(
            sum_users, 2,
            "调用侧去重人数 = u1 ∪ u2(gpt-x=1 / claude-y=1);生产行不得把生产者再计一次: {rows:?}"
        );
        let gpt = rows
            .iter()
            .find(|r| r.key.as_deref() == Some("gpt-x"))
            .unwrap();
        assert_eq!(gpt.calls, 2, "生产行不得抬升调用数");
        assert_eq!(
            gpt.total_tokens, 110,
            "W7:Token 只计成功调用(失败/生产行不抬升)"
        );
    }

    /// WO-154 令①(U1-06):分诊读面与聚合读面同尺 —— 缺省 `all` 不得计入
    /// production 失败行(旧形 dim 轨计三型、带筛选回落明细轨只计调用侧 ⇒
    /// 同端点按筛选切换基座)。
    #[tokio::test]
    async fn wo154_sources_all_direction_counts_call_side_only() {
        let (p, _d) = pool().await; // r1 成功 / r2 失败(未归因)/ r3 成功
        sqlx::query(
            "INSERT INTO call_logs (request_id, record_type, attempt_no, user_id, \
             status, error_source, created_at) \
             VALUES ('r1','production',1,'u2',0,'upstream',1757100000)",
        )
        .execute(&p)
        .await
        .unwrap();
        rebuild_rollup(&p).await.unwrap();

        let out = admin_spec()
            .with_direction(Direction::All)
            .sources(&p)
            .await
            .unwrap();
        let by: std::collections::HashMap<&str, i64> =
            out.sources.iter().map(|r| (r.source, r.calls)).collect();
        assert_eq!(by["upstream"], 0, "生产行失败不得进分诊: {by:?}");
        assert_eq!(
            out.unattributed, 1,
            "调用侧未归因失败 = r2 一条(生产行不得进未归因)"
        );
        assert_eq!(
            out.sources.iter().map(|r| r.calls).sum::<i64>(),
            0,
            "六值分诊零命中(r2 无 error_source)"
        );
    }

    /// UNPENTSEPTIUM_V1(WO-155 D4/T3):方向 = 归属,不再按类型分三态。
    /// own 与 other 各 1 条事实;production 只在生产向可见。
    /// 归属同键恒同:同 (user, credential) 的凭证提交者固定 ⇒ own/other 不共桶,
    /// 故本次用两条不同 credential_id(40/41)保持桶可区分。
    #[tokio::test]
    async fn t3_ownership_splits_called_from_consumed() {
        let (p, _d) = pool().await;
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, virtual_model_id, credential_id, \
                 record_type, credential_ownership, status, created_at, prompt_tokens, \
                 total_tokens, quote_micros, list_micros) VALUES \
             ('own-1','u9',10,40,'consumption','own',1,1757100000,1,1,0,0), \
             ('oth-1','u9',10,41,'consumption','other',1,1757100001,1,1,5,5), \
             ('prod-1','u9',10,42,'production','other',1,1757100002,0,0,0,0)",
        )
        .execute(&p)
        .await
        .unwrap();

        let spec = UsageSpec::for_user("u9".into(), None, None, None, 0);
        let all = spec
            .clone()
            .with_direction(Direction::All)
            .summary(&p)
            .await
            .unwrap();
        assert_eq!(all.calls, 2, "聚合 all = 调用事实(own + other)");
        let called = spec
            .clone()
            .with_direction(Direction::Called)
            .summary(&p)
            .await
            .unwrap();
        assert_eq!(called.calls, 1, "Called = 自有凭证直呼");
        let consumed = spec
            .clone()
            .with_direction(Direction::Consumed)
            .summary(&p)
            .await
            .unwrap();
        assert_eq!(consumed.calls, 1, "Consumed = 经平台他人凭证");
        let produced = spec
            .with_direction(Direction::Produced)
            .summary(&p)
            .await
            .unwrap();
        assert_eq!(produced.calls, 1, "Produced = 账务腿");
    }

    /// T2 回归:Credential 维的 `SeriesCell.key` 是 `Option<String>`,
    /// rollup SQL 旧形直出 `cc.id`(INTEGER)⇒ sqlx ColumnDecode。显式 CAST 文本后
    /// 分组序列必须可解码,且 name/key 两列各就各位。
    #[tokio::test]
    async fn grouped_series_credential_key_decodes_as_text() {
        let (p, _d) = pool().await; // r1..r3 均挂 credential_id=40(label='cred-40')
        let cells = admin_spec()
            .grouped_series(
                &p,
                GroupDim::Credential,
                hermes_core_primitives::time::DAY_SECS,
            )
            .await
            .expect("Credential 维分组必须可解码(INTEGER→String 不得 ColumnDecode)");
        assert!(!cells.is_empty(), "夹具含 credential 行,不得空集");
        assert!(
            cells.iter().all(|c| c.key.as_deref() == Some("40")),
            "key = 凭证 id 的文本形态: {cells:?}"
        );
        assert!(
            cells.iter().all(|c| c.name.as_deref() == Some("cred-40")),
            "name = 凭证 label: {cells:?}"
        );
        let calls: i64 = cells.iter().map(|c| c.calls).sum();
        assert!(calls > 0, "度量必须随行出参: {cells:?}");
    }
}
