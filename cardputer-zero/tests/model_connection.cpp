#include "../src/model_connection.hpp"
#include <cassert>
#include <string>

int main() {
    for (const auto& preset : Presets) {
        ModelConnection draft;
        draft.open(&preset, "https://another.invalid/v1", "other-model");
        assert(draft.url == preset.url && draft.model == preset.model && !draft.key);
        if (!preset.plan_url) { assert(!draft.has_plan()); continue; }
        assert(std::string(draft.mode_label()) == "API");
        assert(draft.field_index(1) == 0 && draft.field_index(4) == 3);
        draft.key = "old-key";
        draft.toggle_plan();
        assert(draft.url == preset.plan_url && draft.model == preset.plan_model);
        assert(draft.key && draft.key->empty());
        assert(std::string(draft.mode_label()) == preset.plan_label);
        draft.toggle_plan();
        assert(draft.url == preset.url && draft.model == preset.model && draft.key->empty());
        draft.open(&preset, std::string(preset.plan_url) + "/", "custom-model");
        assert(std::string(draft.mode_label()) == preset.plan_label);
        assert(draft.model == "custom-model" && !draft.key);
        draft.toggle_plan();
        assert(draft.url == preset.url && draft.model == "custom-model" && draft.key->empty());
        draft.url = "https://custom.invalid/v1";
        assert(std::string(draft.mode_label()) == "自定义");
    }
    for (const auto& preset : Presets) {
        ModelConnection draft;
        if (std::string(preset.name) == "MiMo") {
            draft.open(&preset,"https://token-plan-sgp.xiaomimimo.com/v1/","mimo-v2.6-flash");
            assert(std::string(draft.mode_label()) == "Token Plan");
            assert(draft.url == "https://token-plan-sgp.xiaomimimo.com/v1/");
            draft.toggle_plan();assert(draft.url == preset.url && draft.model == "mimo-v2.6-flash");
        }
        if (std::string(preset.name) == "Qwen") {
            draft.open(&preset,"https://workspace.cn-beijing.maas.aliyuncs.com/compatible-mode/v1","custom-qwen");
            assert(std::string(draft.mode_label()) == "API");
            assert(draft.model == "custom-qwen");
            draft.url = "https://workspace.maas.aliyuncs.com.example/compatible-mode/v1";
            assert(std::string(draft.mode_label()) == "自定义");
        }
    }
    ModelConnection custom;
    custom.open(nullptr,"http://localhost:8000/v1","local");
    assert(!custom.has_plan() && custom.field_index(0) == 0);
    custom.toggle_plan();assert(custom.url == "http://localhost:8000/v1" && !custom.key);
}
