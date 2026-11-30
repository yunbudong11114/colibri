#include "backspace_repeat.hpp"
#include <cassert>
int main() {
    colibri_ui::BackspaceRepeat repeat;
    assert(!repeat.poll(0));
    assert(repeat.press(100));
    assert(!repeat.press(200)); // Duplicate driver key-down must not restart the delay.
    assert(!repeat.poll(549));
    assert(repeat.poll(550));
    assert(!repeat.poll(614));
    assert(repeat.poll(615));
    assert(repeat.poll(1600));
    assert(!repeat.poll(1629));
    assert(repeat.poll(1630));
    repeat.cancel();
    assert(!repeat.poll(10000));
    assert(repeat.press(10000));
    assert(!repeat.poll(10449));
    assert(repeat.poll(11000)); // A stalled frame yields one deletion, never a catch-up burst.
    assert(!repeat.poll(11000));
    repeat.cancel();
    assert(!repeat.poll(20000));
}
