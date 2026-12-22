        assert!(SpeedRankingScores::from_file(path.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn missing_history_uses_neutral_candidate_scores() {
        let path = std::env::temp_dir().join(format!(
            "proxyrift-speed-ranking-neutral-{}-{}.json",
            std::process::id(),
            super::current_epoch_seconds()
        ));
        let configs = vec!["one".to_string(), "two".to_string()];
        SpeedRankingScores::neutral_for_candidates_at_path(
            &configs,
            "no_recent_speed_history",
            path.to_str().unwrap(),
        )
        .expect("create neutral ranking");
        let loaded =
            SpeedRankingScores::from_file(path.to_str().unwrap()).expect("read neutral ranking");
        assert_eq!(loaded.score("one"), 0.5);
        assert_eq!(loaded.score("two"), 0.5);
        assert_eq!(loaded.score("unknown"), 0.5);
        assert_eq!(
            loaded
                .model_report()
                .get("reason")
                .and_then(serde_json::Value::as_str),
            Some("no_recent_speed_history")
        );
        let _ = std::fs::remove_file(path);