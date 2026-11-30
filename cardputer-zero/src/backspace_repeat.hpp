#pragma once
#include <cstdint>

namespace colibri_ui {
// App-owned repeat: the Zero keyboard does not advertise EV_REP.
class BackspaceRepeat {
public:
    bool press(std::uint64_t now) {
        if (held_) return false;
        held_ = true;
        pressed_at_ = now;
        next_at_ = now + 450;
        return true;
    }
    void cancel() { held_ = false; }
    bool poll(std::uint64_t now) {
        if (!held_ || now < next_at_) return false;
        next_at_ = now + (now - pressed_at_ >= 1500 ? 30 : 65);
        return true;
    }
private:
    bool held_ = false;
    std::uint64_t pressed_at_ = 0, next_at_ = 0;
};
}
