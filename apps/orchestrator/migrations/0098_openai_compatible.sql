-- A server of the installation's own that speaks OpenAI's chat completions (Ollama, vLLM, LM Studio,
-- llama.cpp, LiteLLM). Its address is sealed inside the credential, so no column changes.
ALTER TABLE provider_connection DROP CONSTRAINT provider_connection_provider_check;
ALTER TABLE provider_connection ADD CONSTRAINT provider_connection_provider_check
    CHECK (provider IN ('openai', 'anthropic', 'openrouter', 'gemini', 'grok', 'chatgpt', 'supergrok',
        'minimax', 'minimax_cn', 'minimax_plan', 'minimax_plan_cn', 'openai_compatible'));

ALTER TABLE provider_saved DROP CONSTRAINT provider_saved_provider_check;
ALTER TABLE provider_saved ADD CONSTRAINT provider_saved_provider_check
    CHECK (provider IN ('openai', 'anthropic', 'openrouter', 'gemini', 'grok', 'minimax', 'minimax_cn',
        'openai_compatible'));

ALTER TABLE task_settings DROP CONSTRAINT task_settings_provider_check;
ALTER TABLE task_settings ADD CONSTRAINT task_settings_provider_check
    CHECK (provider IN ('openai', 'anthropic', 'openrouter', 'gemini', 'grok', 'minimax', 'minimax_cn',
        'openai_compatible'));

ALTER TABLE personal_providers DROP CONSTRAINT personal_providers_provider_check;
ALTER TABLE personal_providers ADD CONSTRAINT personal_providers_provider_check
    CHECK (provider IN ('openai', 'anthropic', 'openrouter', 'gemini', 'grok', 'minimax', 'minimax_cn',
        'openai_compatible'));
