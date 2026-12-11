// A chat component's sandboxed Luau state, and the only way into it. Luau
// raises errors as C++ exceptions, which must never unwind through Java
// frames: all that can raise runs in `component.cpp` under a protected call,
// and each function here returns instead, with what happened in `out`.
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

struct lua_State;

namespace sheprd {

struct Limits {
    size_t memory;
    // Interrupt checks per call, roughly one per loop turn and call.
    uint64_t interrupts;
    // Wall time per call: one check may stand for megabytes of `string.find`.
    uint64_t milliseconds;
};

// Checked values cross as bytes both ways, a tag before each: lengths and
// counts are 4 bytes and numbers 8, little-endian (`Wire.kt`).
enum class Tag : uint8_t { Nil, False, True, Number, String, List, Map };

class Component {
public:
    explicit Component(Limits limits);
    ~Component();
    Component(const Component&) = delete;
    Component& operator=(const Component&) = delete;

    // Runs the kit, seals the globals, then the component's source and its
    // `init`. Both are always text: Luau bytecode is not verified when loaded.
    bool load(const std::string& kit, const std::string& source);
    // Hands `msg`, as bytes, to `update`; `out` is its effects.
    bool update(const std::string& msg);
    // `out` is the tree.
    bool view();

    // The last call's result as bytes or, when it returned false, its error.
    std::string out;

private:
    using Step = int (*)(lua_State*);

    bool call(Step step);

    static Component* of(lua_State* L);
    static void* allocate(void* data, void* block, size_t before, size_t after);
    static void interrupt(lua_State* L, int gc);
    static int open_libraries(lua_State* L);
    static int run_kit(lua_State* L);
    static int seal(lua_State* L);
    static int run_source(lua_State* L);
    static int run_init(lua_State* L);
    static int run_update(lua_State* L);
    static int run_view(lua_State* L);

    Limits limits;
    lua_State* L = nullptr;
    int kit = -1;
    // What the running step reads: a chunk's bytecode, or a message.
    std::string in;
    size_t used = 0;
    uint64_t ticks = 0;
    uint64_t deadline = 0;
    // The limits bind only inside `call`, where exceeding one is caught.
    bool armed = false;
};

} // namespace sheprd
