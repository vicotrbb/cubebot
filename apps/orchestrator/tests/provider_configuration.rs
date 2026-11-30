use crate::support;
use cubebot_orchestrator::{
    connections::{ConfigureProvider, Connections, Credentials},
    identity::{Identity, IdentityError},
};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn provider_is_encrypted_durable_and_administered_with_revision_checks() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    identity
        .create_account(&admin, "member", "member password", false, Uuid::new_v4())
        .await
        .unwrap();
    let session = identity.login("member", "member password").await.unwrap();
    let member = identity.authenticate(&session.token).await.unwrap();
    let connections = Connections::new(pool.clone(), Credentials::new([7; 32]));
    let input = ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 0,
        provider: cubebot_protocol::runtime::ProviderKind::Openai,
        model: "test-model".into(),
        context_window: Some(200_000),
        api_key: Some("secret-provider-key".into()),
        access: None,
        reasoning_effort: None,
    };
    assert!(matches!(
        connections.configure(&member, &input).await,
        Err(IdentityError::Forbidden)
    ));
    let configured = connections.configure(&admin, &input).await.unwrap();
    assert_eq!(configured.revision, 1);
    assert_eq!(
        connections
            .configure(&admin, &input)
            .await
            .unwrap()
            .revision,
        1
    );
    assert!(matches!(
        connections.inspect(&member).await,
        Err(IdentityError::Forbidden)
    ));
    let encrypted: Vec<u8> = sqlx::query_scalar!(
        r#"
        SELECT credential AS "credential!"
        FROM provider_connection
        "#
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let key = input.api_key.as_deref().unwrap();
    assert!(
        !encrypted
            .windows(key.len())
            .any(|window| window == key.as_bytes())
    );
    let restarted = Connections::new(pool, Credentials::new([7; 32]));
    assert_eq!(
        restarted.inspect(&admin).await.unwrap().unwrap().model,
        "test-model"
    );
    let stale = ConfigureProvider {
        request_id: Uuid::new_v4(),
        ..input
    };
    assert!(matches!(
        restarted.configure(&admin, &stale).await,
        Err(IdentityError::Conflict)
    ));
    let windowless = ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 1,
        context_window: None,
        ..stale
    };
    assert!(matches!(
        restarted.configure(&admin, &windowless).await,
        Err(IdentityError::InvalidInput)
    ));
    let anthropic = ConfigureProvider {
        provider: cubebot_protocol::runtime::ProviderKind::Anthropic,
        ..windowless
    };
    restarted.configure(&admin, &anthropic).await.unwrap();
    let current = restarted.inspect(&admin).await.unwrap().unwrap();
    assert_eq!(
        current.provider,
        cubebot_protocol::runtime::ProviderKind::Anthropic
    );
    assert_eq!((current.revision, current.context_window), (2, None));
    let model_only = ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 2,
        model: "other-model".into(),
        api_key: None,
        ..anthropic
    };
    restarted.configure(&admin, &model_only).await.unwrap();
    assert!(restarted.key_matches().await.unwrap());
    assert_eq!(
        restarted.inspect(&admin).await.unwrap().unwrap().model,
        "other-model"
    );
    let leveled = |effort| ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 3,
        provider: cubebot_protocol::runtime::ProviderKind::Anthropic,
        model: "other-model".into(),
        context_window: None,
        api_key: None,
        access: None,
        reasoning_effort: Some(Some(effort)),
    };
    use cubebot_protocol::runtime::Effort::{Minimal, Xhigh};
    assert!(matches!(
        restarted.configure(&admin, &leveled(Minimal)).await,
        Err(IdentityError::InvalidInput)
    ));
    restarted.configure(&admin, &leveled(Xhigh)).await.unwrap();
    let current = restarted.inspect(&admin).await.unwrap().unwrap();
    assert_eq!(current.reasoning_effort, Some(Xhigh));
    let kept = ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 4,
        provider: cubebot_protocol::runtime::ProviderKind::Anthropic,
        model: "other-model".into(),
        context_window: None,
        api_key: None,
        access: None,
        reasoning_effort: None,
    };
    restarted.configure(&admin, &kept).await.unwrap();
    let current = restarted.inspect(&admin).await.unwrap().unwrap();
    assert_eq!(current.reasoning_effort, Some(Xhigh));
    let switched = ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 5,
        provider: cubebot_protocol::runtime::ProviderKind::Openrouter,
        context_window: Some(200_000),
        ..model_only
    };
    assert!(matches!(
        restarted.configure(&admin, &switched).await,
        Err(IdentityError::InvalidInput)
    ));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn switching_providers_keeps_each_key_until_it_is_forgotten() {
    use cubebot_protocol::runtime::ProviderKind::{Openai, Openrouter};
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    let connections = Connections::new(pool.clone(), Credentials::new([7; 32]));
    let configure = |revision, provider, model: &str, key: Option<&str>| ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: revision,
        provider,
        model: model.into(),
        context_window: Some(200_000),
        api_key: key.map(Into::into),
        access: None,
        reasoning_effort: None,
    };
    let input = configure(0, Openai, "gpt", Some("openai-key"));
    connections.configure(&admin, &input).await.unwrap();
    assert!(connections.saved(&admin).await.unwrap().is_empty());
    let input = configure(1, Openrouter, "vendor/model:free", None);
    assert!(matches!(
        connections.configure(&admin, &input).await,
        Err(IdentityError::InvalidInput)
    ));
    let input = configure(1, Openrouter, "~vendor/model:free", Some("router-key"));
    connections.configure(&admin, &input).await.unwrap();
    let saved = connections.saved(&admin).await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].provider, Openai);
    assert_eq!(saved[0].model, "gpt");
    let stored: Vec<u8> = sqlx::query_scalar!("SELECT credential FROM provider_saved")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!stored.windows(10).any(|bytes| bytes == b"openai-key"));
    let input = configure(2, Openai, "gpt", None);
    connections.configure(&admin, &input).await.unwrap();
    assert!(connections.key_matches().await.unwrap());
    let saved = connections.saved(&admin).await.unwrap();
    assert_eq!(saved[0].provider, Openrouter);
    connections.forget(&admin, Openrouter).await.unwrap();
    assert!(connections.saved(&admin).await.unwrap().is_empty());
    assert!(matches!(
        connections.forget(&admin, Openrouter).await,
        Err(IdentityError::NotFound)
    ));
    let input = configure(3, Openrouter, "vendor/model:free", None);
    assert!(matches!(
        connections.configure(&admin, &input).await,
        Err(IdentityError::InvalidInput)
    ));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn about_reports_the_running_installation_and_its_default_model() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    let about = cubebot_orchestrator::operations::about::about(&pool)
        .await
        .unwrap();
    assert_eq!(about.version, env!("CARGO_PKG_VERSION"));
    assert_eq!((about.people, about.agents, about.teams), (1, 0, 0));
    assert!(about.provider.is_none() && about.database_bytes > 0);
    assert!(!about.postgres_version.is_empty());
    Connections::new(pool.clone(), Credentials::new([7; 32]))
        .configure(
            &admin,
            &ConfigureProvider {
                request_id: Uuid::new_v4(),
                expected_revision: 0,
                provider: cubebot_protocol::runtime::ProviderKind::Anthropic,
                model: "default-model".into(),
                context_window: Some(200_000),
                api_key: Some("anthropic-key".into()),
                access: None,
                reasoning_effort: None,
            },
        )
        .await
        .unwrap();
    let about = cubebot_orchestrator::operations::about::about(&pool)
        .await
        .unwrap();
    assert_eq!(about.provider.as_deref(), Some("anthropic"));
    assert_eq!(about.model.as_deref(), Some("default-model"));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_server_of_ones_own_needs_its_address_in_the_key() {
    use cubebot_protocol::runtime::ProviderKind::OpenaiCompatible;
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    let connections = Connections::new(pool.clone(), Credentials::new([7; 32]));
    let configure = |key: &str| ConfigureProvider {
        request_id: Uuid::new_v4(),
        expected_revision: 0,
        provider: OpenaiCompatible,
        model: "qwen3:8b".into(),
        context_window: Some(32_768),
        api_key: Some(key.into()),
        access: None,
        reasoning_effort: None,
    };
    for refused in [
        "sk-only-a-key",
        r#"{"url":"file:///etc/passwd"}"#,
        r#"{"url":"http://user:pass@ollama:11434"}"#,
    ] {
        assert!(matches!(
            connections.configure(&admin, &configure(refused)).await,
            Err(IdentityError::InvalidInput)
        ));
    }
    let credential = r#"{"url":"http://192.168.1.20:11434"}"#;
    let configured = connections
        .configure(&admin, &configure(credential))
        .await
        .unwrap();
    assert_eq!(configured.revision, 1);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT credential FROM provider_connection")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!stored.windows(12).any(|bytes| bytes == b"192.168.1.20"));
}
