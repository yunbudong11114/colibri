#pragma once
#include <optional>
#include <string>
#include <cstddef>

struct ProviderPreset {
    const char* name;
    const char* url;
    const char* model;
    const char* plan_url = nullptr;
    const char* plan_model = nullptr;
    const char* plan_label = nullptr;
};

constexpr ProviderPreset Presets[]{
    {"OpenAI", "https://api.openai.com/v1", "gpt-4.1-mini"},
    {"DeepSeek", "https://api.deepseek.com", "deepseek-flash"},
    {"Qwen", "https://dashscope.aliyuncs.com/compatible-mode/v1", "qwen-plus",
     "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1", "auto", "Token Plan"},
    {"GLM", "https://open.bigmodel.cn/api/paas/v4", "glm-4.7",
     "https://open.bigmodel.cn/api/coding/paas/v4", "glm-4.7", "Coding Plan"},
    {"MiMo", "https://api.xiaomimimo.com/v1", "mimo-v2.6-pro",
     "https://token-plan-cn.xiaomimimo.com/v1", "mimo-v2.6-pro", "Token Plan"},
    {"OpenRouter", "https://openrouter.ai/api/v1", "openrouter/auto"},
    {"Ollama", "http://127.0.0.1:11434/v1", ""},
};

inline bool same_model_endpoint(std::string left, std::string right) {
    while (!left.empty() && left.back() == '/') left.pop_back();
    while (!right.empty() && right.back() == '/') right.pop_back();
    return left == right;
}

struct ModelConnection {
    const ProviderPreset* provider = nullptr;
    std::string url, model;
    std::optional<std::string> key;

    bool has_plan() const { return provider && provider->plan_url; }
    bool is_plan_url(const std::string& address) const {
        if (!has_plan()) return false;
        if (same_model_endpoint(address, provider->plan_url)) return true;
        return std::string(provider->name) == "MiMo" &&
            (same_model_endpoint(address, "https://token-plan-sgp.xiaomimimo.com/v1") ||
             same_model_endpoint(address, "https://token-plan-ams.xiaomimimo.com/v1"));
    }
    bool is_api_url(std::string address) const {
        if (!provider) return false;
        if (same_model_endpoint(address, provider->url)) return true;
        if (std::string(provider->name) != "Qwen") return false;
        if (same_model_endpoint(address, "https://dashscope-intl.aliyuncs.com/compatible-mode/v1") ||
            same_model_endpoint(address, "https://dashscope-us.aliyuncs.com/compatible-mode/v1")) return true;
        while (!address.empty() && address.back() == '/') address.pop_back();
        if (address.compare(0,8,"https://") != 0) return false;
        const auto slash = address.find('/',8);
        if (slash == std::string::npos || address.substr(slash) != "/compatible-mode/v1") return false;
        const auto host = address.substr(8,slash-8);
        const std::string suffix = ".maas.aliyuncs.com";
        return host.size() > suffix.size() && host.compare(host.size()-suffix.size(),suffix.size(),suffix) == 0 &&
            host.find('@') == std::string::npos && !is_plan_url(address);
    }
    const char* mode_label() const {
        if (!has_plan()) return "API";
        if (is_plan_url(url)) return provider->plan_label;
        return is_api_url(url) ? "API" : "自定义";
    }
    void open(const ProviderPreset* preset, const std::string& saved_url, const std::string& saved_model) {
        provider = preset;
        url = preset ? preset->url : saved_url;
        if (preset && (is_api_url(saved_url) || is_plan_url(saved_url))) url = saved_url;
        model = preset && !same_model_endpoint(url, saved_url) ? preset->model : saved_model;
        key.reset();
    }
    void toggle_plan() {
        if (!has_plan()) return;
        const bool plan = !is_plan_url(url);
        const auto previous_model = plan ? provider->model : provider->plan_model;
        if (model == previous_model) model = plan ? provider->plan_model : provider->model;
        url = plan ? provider->plan_url : provider->url;
        key = "";
    }
    std::size_t field_index(std::size_t selection) const { return selection - (has_plan() ? 1 : 0); }
};
