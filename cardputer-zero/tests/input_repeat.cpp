#include "input.hpp"
#include <cassert>
#include <chrono>
#include <thread>
#if COLIBRI_DESKTOP
#include <SDL.h>
void event(unsigned code,int value) {
    SDL_Event event{};
    event.type=value?SDL_KEYDOWN:SDL_KEYUP;
    event.key.keysym.sym=static_cast<SDL_Keycode>(code);
    event.key.keysym.scancode=SDL_GetScancodeFromKey(static_cast<SDL_Keycode>(code));
    event.key.repeat=value==2;
    assert(SDL_PushEvent(&event)==1);
}
constexpr auto Delete=SDLK_BACKSPACE,Other=SDLK_a;
#else
#include <cstdlib>
#include <fcntl.h>
#include <linux/input.h>
#include <sys/stat.h>
#include <unistd.h>
#include <string>
int writer=-1;
void event(unsigned code,int value) {
    input_event event{};event.type=EV_KEY;event.code=static_cast<unsigned short>(code);event.value=value;
    assert(write(writer,&event,sizeof(event))==sizeof(event));
}
constexpr auto Delete=KEY_BACKSPACE,Other=KEY_A;
#endif
void wait_repeat_delay(){std::this_thread::sleep_for(std::chrono::milliseconds(500));}
int main(){
#if COLIBRI_DESKTOP
    assert(SDL_Init(SDL_INIT_VIDEO|SDL_INIT_EVENTS)==0);
#else
    std::string path="/tmp/colibri-repeat-test-"+std::to_string(getpid());
    assert(mkfifo(path.c_str(),0600)==0);setenv("COLIBRI_KEYBOARD",path.c_str(),1);setenv("COLIBRI_STANDARD_KEYMAP","1",1);
#endif
    unsigned deletes=0;auto key=[&](Key value){if(value==Key::Backspace)++deletes;};auto text=[](const std::string&){};
    assert(poll_input(key,text));
#if !COLIBRI_DESKTOP
    writer=open(path.c_str(),O_WRONLY|O_NONBLOCK);assert(writer>=0);
#endif
    event(Delete,1);assert(poll_input(key,text));assert(deletes==1);
    event(Delete,2);assert(poll_input(key,text));assert(deletes==1);
    wait_repeat_delay();assert(poll_input(key,text));assert(deletes==2);
    event(Delete,0);assert(poll_input(key,text));wait_repeat_delay();assert(poll_input(key,text));assert(deletes==2);
    event(Delete,1);assert(poll_input(key,text));assert(deletes==3);
    event(Other,1);assert(poll_input(key,text));wait_repeat_delay();assert(poll_input(key,text));assert(deletes==3);event(Delete,0);event(Other,0);assert(poll_input(key,text));
    event(Delete,1);assert(poll_input(key,text,[](unsigned,int){return true;}));wait_repeat_delay();assert(poll_input(key,text));assert(deletes==3);event(Delete,0);assert(poll_input(key,text));
#if COLIBRI_DESKTOP
    event(Delete,1);assert(poll_input(key,text));assert(deletes==4);
    SDL_Event lost{};lost.type=SDL_WINDOWEVENT;lost.window.event=SDL_WINDOWEVENT_FOCUS_LOST;assert(SDL_PushEvent(&lost)==1);assert(poll_input(key,text));wait_repeat_delay();assert(poll_input(key,text));assert(deletes==4);SDL_Quit();
#else
    event(Delete,1);assert(poll_input(key,text));assert(deletes==4);close(writer);assert(poll_input(key,text));wait_repeat_delay();assert(poll_input(key,text));assert(deletes==4);unlink(path.c_str());
#endif
}
