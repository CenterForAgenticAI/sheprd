#include "component.h"

#include <chrono>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <new>

#include "lua.h"
#include "luacode.h"
#include "lualib.h"

namespace sheprd {
namespace {

// Past what the kit lets a tree or an effect hold.
constexpr size_t kMaxOut = 4 * 1024 * 1024;
constexpr int kMaxDepth = 100;
constexpr size_t kMaxError = 2048;
// Interrupt checks between looks at the clock.
constexpr uint64_t kTicksPerClock = 64;

// Code loading, environments, output and the collector stay out of reach.
constexpr const char* kRemoved[] = {
    "collectgarbage", "gcinfo", "getfenv", "loadstring", "newproxy", "print", "require", "setfenv",
};

uint64_t now_ms() {
    using namespace std::chrono;
    return static_cast<uint64_t>(duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count());
}

int unix_time(lua_State* L) {
    lua_pushnumber(L, static_cast<double>(std::time(nullptr)));
    return 1;
}

// `string.find` and `string.split` look for plain text without a check of
// the budget, in time that grows with both lengths: past this the two would
// hold up every component for longer than any call may take.
constexpr double kMaxSearch = 256.0 * 1024 * 1024;

// The library's function is the upvalue.
int bounded_search(lua_State* L) {
    size_t text = 0;
    size_t sought = 0;
    if (lua_type(L, 1) == LUA_TSTRING && lua_type(L, 2) == LUA_TSTRING) {
        lua_tolstring(L, 1, &text);
        lua_tolstring(L, 2, &sought);
    }
    if (static_cast<double>(text) * static_cast<double>(sought) > kMaxSearch) {
        luaL_error(L, "too much text to search");
    }
    int arguments = lua_gettop(L);
    lua_pushvalue(L, lua_upvalueindex(1));
    lua_insert(L, 1);
    lua_call(L, arguments, LUA_MULTRET);
    return lua_gettop(L);
}

void bound_search(lua_State* L, const char* name) {
    lua_getglobal(L, LUA_STRLIBNAME);
    lua_getfield(L, -1, name);
    lua_pushcclosure(L, bounded_search, name, 1);
    lua_setfield(L, -2, name);
    lua_pop(L, 1);
}

std::string compile(const std::string& source) {
    size_t size = 0;
    char* bytecode = luau_compile(source.data(), source.size(), nullptr, &size);
    if (bytecode == nullptr) {
        throw std::bad_alloc();
    }
    std::string compiled(bytecode, size);
    std::free(bytecode);
    return compiled;
}

class Writer {
public:
    Writer(lua_State* L, std::string& out) : L(L), out(out) {}

    // The value on top of the stack, which stays there. The kit checked it:
    // a table with a string key is a map, and any other a list.
    void value(int depth) {
        if (depth > kMaxDepth) {
            luaL_error(L, "the component's view is nested too deep");
        }
        luaL_checkstack(L, 4, "the component's view is nested too deep");
        switch (lua_type(L, -1)) {
        case LUA_TNIL:
            return tag(Tag::Nil);
        case LUA_TBOOLEAN:
            return tag(lua_toboolean(L, -1) ? Tag::True : Tag::False);
        case LUA_TNUMBER: {
            double number = lua_tonumber(L, -1);
            tag(Tag::Number);
            return bytes(&number, sizeof number);
        }
        case LUA_TSTRING:
            tag(Tag::String);
            return string(-1);
        case LUA_TTABLE:
            return table(depth);
        default:
            luaL_error(L, "the component returned a %s", luaL_typename(L, -1));
        }
    }

private:
    void table(int depth) {
        uint32_t named = 0;
        lua_pushnil(L);
        while (lua_next(L, -2) != 0) {
            named += lua_type(L, -2) == LUA_TSTRING ? 1 : 0;
            lua_pop(L, 1);
        }
        if (named == 0) {
            uint32_t length = static_cast<uint32_t>(lua_objlen(L, -1));
            tag(Tag::List);
            bytes(&length, sizeof length);
            for (uint32_t index = 1; index <= length; ++index) {
                lua_rawgeti(L, -1, static_cast<int>(index));
                value(depth + 1);
                lua_pop(L, 1);
            }
            return;
        }
        tag(Tag::Map);
        bytes(&named, sizeof named);
        lua_pushnil(L);
        while (lua_next(L, -2) != 0) {
            if (lua_type(L, -2) == LUA_TSTRING) {
                string(-2);
                value(depth + 1);
            }
            lua_pop(L, 1);
        }
    }

    void tag(Tag tag) {
        uint8_t byte = static_cast<uint8_t>(tag);
        bytes(&byte, 1);
    }

    void string(int index) {
        size_t length = 0;
        const char* text = lua_tolstring(L, index, &length);
        uint32_t size = static_cast<uint32_t>(length);
        bytes(&size, sizeof size);
        bytes(text, length);
    }

    void bytes(const void* data, size_t size) {
        if (out.size() + size > kMaxOut) {
            luaL_error(L, "the component's view is too large");
        }
        out.append(static_cast<const char*>(data), size);
    }

    lua_State* L;
    std::string& out;
};

class Reader {
public:
    Reader(lua_State* L, const std::string& in) : L(L), in(in) {}

    // Pushes the next value.
    void value(int depth) {
        if (depth > kMaxDepth) {
            broken();
        }
        luaL_checkstack(L, 4, "message");
        uint8_t tag = 0;
        bytes(&tag, 1);
        switch (static_cast<Tag>(tag)) {
        case Tag::Nil:
            return lua_pushnil(L);
        case Tag::False:
            return lua_pushboolean(L, 0);
        case Tag::True:
            return lua_pushboolean(L, 1);
        case Tag::Number: {
            double number = 0;
            bytes(&number, sizeof number);
            return lua_pushnumber(L, number);
        }
        case Tag::String:
            return string();
        case Tag::List: {
            uint32_t length = count();
            lua_newtable(L);
            for (uint32_t index = 1; index <= length; ++index) {
                value(depth + 1);
                lua_rawseti(L, -2, static_cast<int>(index));
            }
            return;
        }
        case Tag::Map: {
            uint32_t length = count();
            lua_newtable(L);
            for (uint32_t index = 0; index < length; ++index) {
                string();
                value(depth + 1);
                lua_rawset(L, -3);
            }
            return;
        }
        }
        broken();
    }

private:
    [[noreturn]] void broken() { luaL_error(L, "the message cannot be read"); }

    // Each entry takes a byte at least, so a count past the end is refused.
    uint32_t count() {
        uint32_t found = 0;
        bytes(&found, sizeof found);
        if (found > in.size() - at) {
            broken();
        }
        return found;
    }

    void string() {
        uint32_t length = count();
        lua_pushlstring(L, in.data() + at, length);
        at += length;
    }

    void bytes(void* into, size_t size) {
        if (size > in.size() - at) {
            broken();
        }
        std::memcpy(into, in.data() + at, size);
        at += size;
    }

    lua_State* L;
    const std::string& in;
    size_t at = 0;
};

} // namespace

Component::Component(Limits limits) : limits(limits) {
    L = lua_newstate(allocate, this);
    if (L == nullptr) {
        throw std::bad_alloc();
    }
    lua_callbacks(L)->userdata = this;
    lua_callbacks(L)->interrupt = interrupt;
}

Component::~Component() {
    lua_close(L);
}

Component* Component::of(lua_State* L) {
    return static_cast<Component*>(lua_callbacks(L)->userdata);
}

void* Component::allocate(void* data, void* block, size_t before, size_t after) {
    auto* self = static_cast<Component*>(data);
    if (after == 0) {
        std::free(block);
        self->used -= before;
        return nullptr;
    }
    if (self->armed && after > before && self->used + (after - before) > self->limits.memory) {
        return nullptr;
    }
    void* grown = std::realloc(block, after);
    if (grown != nullptr) {
        self->used += after;
        self->used -= before;
    }
    return grown;
}

// Once over, every later check raises again: a component that catches the
// error with `pcall` in a loop still ends.
void Component::interrupt(lua_State* L, int gc) {
    Component* self = of(L);
    if (gc >= 0 || !self->armed) {
        return;
    }
    ++self->ticks;
    if (self->ticks > self->limits.interrupts) {
        luaL_error(L, "the component ran past its instruction budget");
    }
    if (self->ticks % kTicksPerClock == 0 && now_ms() > self->deadline) {
        self->ticks = self->limits.interrupts;
        luaL_error(L, "the component ran for too long");
    }
}

// One step with a fresh budget and the memory cap armed.
bool Component::call(Step step) {
    out.clear();
    // Luau frees nothing when an allocation fails, so garbage from earlier
    // calls would count against this one.
    if (used > limits.memory / 2) {
        lua_gc(L, LUA_GCCOLLECT, 0);
    }
    lua_pushcfunction(L, step, "component");
    ticks = 0;
    deadline = now_ms() + limits.milliseconds;
    armed = true;
    int status = lua_pcall(L, 0, 0, 0);
    armed = false;
    if (status != 0) {
        // Not `tostring`: a component's error may be a table with its own.
        size_t length = 0;
        const char* text = lua_type(L, -1) == LUA_TSTRING ? lua_tolstring(L, -1, &length) : nullptr;
        out = text != nullptr ? std::string(text, length < kMaxError ? length : kMaxError)
                              : std::string("the component raised a ") + luaL_typename(L, -1);
    }
    lua_settop(L, 0);
    return status == 0;
}

int Component::open_libraries(lua_State* L) {
    const luaL_Reg libraries[] = {
        {"", luaopen_base},
        {LUA_TABLIBNAME, luaopen_table},
        {LUA_STRLIBNAME, luaopen_string},
        {LUA_MATHLIBNAME, luaopen_math},
        {LUA_BITLIBNAME, luaopen_bit32},
        {LUA_UTF8LIBNAME, luaopen_utf8},
        {LUA_BUFFERLIBNAME, luaopen_buffer},
    };
    for (const luaL_Reg& library : libraries) {
        lua_pushcfunction(L, library.func, nullptr);
        lua_pushstring(L, library.name);
        lua_call(L, 1, 0);
    }
    bound_search(L, "find");
    bound_search(L, "split");
    for (const char* name : kRemoved) {
        lua_pushnil(L);
        lua_setglobal(L, name);
    }
    return 0;
}

int Component::run_kit(lua_State* L) {
    Component* self = of(L);
    if (luau_load(L, "=kit.luau", self->in.data(), self->in.size(), 0) != 0) {
        lua_error(L);
    }
    lua_pushcfunction(L, unix_time, "now");
    lua_call(L, 1, 1);
    luaL_checktype(L, -1, LUA_TTABLE);
    self->kit = lua_ref(L, -1);
    return 0;
}

// Freezes the libraries and the kit's globals; the component's own go in a
// table on top.
int Component::seal(lua_State* L) {
    luaL_sandbox(L);
    luaL_sandboxthread(L);
    return 0;
}

int Component::run_source(lua_State* L) {
    Component* self = of(L);
    if (luau_load(L, "=main.luau", self->in.data(), self->in.size(), 0) != 0) {
        lua_error(L);
    }
    lua_call(L, 0, 0);
    return 0;
}

int Component::run_init(lua_State* L) {
    lua_getref(L, of(L)->kit);
    lua_getfield(L, -1, "init");
    lua_call(L, 0, 0);
    return 0;
}

int Component::run_update(lua_State* L) {
    Component* self = of(L);
    lua_getref(L, self->kit);
    lua_getfield(L, -1, "update");
    Reader(L, self->in).value(0);
    lua_call(L, 1, 1);
    Writer(L, self->out).value(0);
    return 0;
}

int Component::run_view(lua_State* L) {
    Component* self = of(L);
    lua_getref(L, self->kit);
    lua_getfield(L, -1, "view");
    lua_call(L, 0, 1);
    Writer(L, self->out).value(0);
    return 0;
}

bool Component::load(const std::string& kit_source, const std::string& source) {
    if (!call(open_libraries)) {
        return false;
    }
    in = compile(kit_source);
    if (!call(run_kit) || !call(seal)) {
        return false;
    }
    in = compile(source);
    bool ran = call(run_source) && call(run_init);
    in.clear();
    return ran;
}

bool Component::update(const std::string& msg) {
    in = msg;
    bool ran = call(run_update);
    in.clear();
    return ran;
}

bool Component::view() {
    return call(run_view);
}

} // namespace sheprd
