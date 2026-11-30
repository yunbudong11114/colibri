// Native LVGL integration checks. Run each named case in a fresh process.
#define main production_main
#ifndef TEST_MAIN
#define TEST_MAIN "../src/main.cpp"
#endif
#include TEST_MAIN
#undef main
#include <iostream>

lv_obj_t* composer(lv_obj_t* root) {
    lv_obj_update_layout(root);
    for (uint32_t i = 0; i < lv_obj_get_child_count(root); ++i) {
        auto* item = lv_obj_get_child(root, i);
        if (lv_obj_check_type(item, &lv_label_class) &&
            lv_obj_get_height(item) == 24 && lv_obj_get_width(item) == 306)
            return item;
    }
    return nullptr;
}

int main(int argc, char** argv) {
    if (argc != 2) {
        std::cerr << "Specify a draft viewport test case\n";
        return 2;
    }
    setenv("COLIBRI_WORKER", "/bin/cat", 1);
    lv_init();
    lv_tick_set_cb(ticks);
    lv_sdl_window_create(320, 170);
    WorkerLink worker;
    View view(worker);
    view.update_startup(2000);
    auto* input = composer(lv_screen_active());
    if (!input) return 2;
    auto preview = [&] { return std::string(lv_label_get_text(input)); };
    std::string name = argv[1], longline;
    for (int i = 0; i < 10; ++i) longline += "0123456789";
    view.key(Key::Tab);
    bool ok = false;

    if (name == "english-delete") {
        view.text(longline);
        for (int i = 0; i < 70; ++i) view.key(Key::Backspace);
        ok = preview() == longline.substr(0, 30) + "|";
    } else if (name == "chinese-delete") {
        std::string text;
        for (int i = 0; i < 60; ++i) text += "中文";
        view.receive(json{{"type", "draft"}, {"text", text}});
        for (int i = 0; i < 110; ++i) view.key(Key::Backspace);
        ok = preview() == text.substr(0, 30) + "|";
    } else if (name == "cursor") {
        view.text(longline);
        const auto end = preview();
        view.key(Key::DraftStart);
        const bool home = preview().rfind("|0123", 0) == 0;
        view.key(Key::DraftEnd);
        const bool tail = preview() == end;
        for (int i = 0; i < 100; ++i) view.key(Key::Left);
        const bool left = preview().rfind("|0123", 0) == 0;
        for (int i = 0; i < 100; ++i) view.key(Key::Right);
        ok = home && tail && left && preview() == end;
    } else if (name == "middle-delete") {
        view.text(longline);
        for (int i = 0; i < 30; ++i) view.key(Key::Left);
        for (int i = 0; i < 60; ++i) view.key(Key::Backspace);
        ok = preview().substr(0, preview().find('|')) == longline.substr(0, 10);
    } else if (name == "pinyin-delete") {
        view.text(longline);
        const auto before = preview();
        view.key(Key::Tab);
        for (char c : std::string("nihao")) view.text(std::string(1, c));
        for (int i = 0; i < 5; ++i) view.key(Key::Backspace);
        ok = preview() == before;
    } else if (name == "menu-backspace") {
        view.text("Keep this draft");
        const auto before = preview();
        view.key(Key::Escape);
        view.key(Key::Backspace);
        view.key(Key::Escape);
        ok = preview() == before;
    } else if (name == "config-delete") {
        view.receive(json{{"type", "settings"}, {"fields", json::array({
            {{"key", "vision.model"}, {"value", longline}}
        })}});
        view.key(Key::Escape);
        view.key(Key::Down);
        view.key(Key::Down);
        view.key(Key::Enter);
        view.key(Key::Down);
        view.key(Key::Enter);
        view.key(Key::Enter);
        for (int i = 0; i < 70; ++i) view.key(Key::Backspace);
        ok = preview() == longline.substr(0, 30) + "|";
    }
    std::cout << name << ' ' << (ok ? "PASS" : "FAIL") << " visible=" << preview() << '\n';
    return ok ? 0 : 1;
}
