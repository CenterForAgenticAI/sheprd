// The JNI side of `LuauNative`. Each function catches everything, so no C++
// exception crosses into Java; results are a status byte, 0 when it went
// well, then the value's bytes or the error's text.

#include <jni.h>

#include <exception>
#include <string>

#include "component.h"

namespace {

using sheprd::Component;

std::string read(JNIEnv* env, jbyteArray array) {
    std::string bytes(static_cast<size_t>(env->GetArrayLength(array)), '\0');
    env->GetByteArrayRegion(array, 0, static_cast<jsize>(bytes.size()), reinterpret_cast<jbyte*>(bytes.data()));
    return bytes;
}

jbyteArray result(JNIEnv* env, bool ran, const char* data, size_t size) {
    jbyteArray array = env->NewByteArray(static_cast<jsize>(size + 1));
    if (array != nullptr) {
        jbyte status = ran ? 0 : 1;
        env->SetByteArrayRegion(array, 0, 1, &status);
        env->SetByteArrayRegion(array, 1, static_cast<jsize>(size), reinterpret_cast<const jbyte*>(data));
    }
    return array;
}

template <typename Call>
jbyteArray guarded(JNIEnv* env, jlong handle, Call call) {
    auto* component = reinterpret_cast<Component*>(handle);
    std::string error;
    try {
        bool ran = call(*component);
        return result(env, ran, component->out.data(), component->out.size());
    } catch (const std::exception& raised) {
        error = raised.what();
    } catch (...) {
        error = "the component stopped";
    }
    return result(env, false, error.data(), error.size());
}

} // namespace

extern "C" {

JNIEXPORT jlong JNICALL Java_org_sheprd_luau_LuauNative_open(JNIEnv*, jobject, jlong memory, jlong interrupts, jlong milliseconds) {
    try {
        return reinterpret_cast<jlong>(new Component({
            static_cast<size_t>(memory),
            static_cast<uint64_t>(interrupts),
            static_cast<uint64_t>(milliseconds),
        }));
    } catch (...) {
        return 0;
    }
}

JNIEXPORT void JNICALL Java_org_sheprd_luau_LuauNative_close(JNIEnv*, jobject, jlong handle) {
    delete reinterpret_cast<Component*>(handle);
}

JNIEXPORT jbyteArray JNICALL Java_org_sheprd_luau_LuauNative_load(JNIEnv* env, jobject, jlong handle, jbyteArray kit, jbyteArray source) {
    return guarded(env, handle, [&](Component& component) { return component.load(read(env, kit), read(env, source)); });
}

JNIEXPORT jbyteArray JNICALL Java_org_sheprd_luau_LuauNative_update(JNIEnv* env, jobject, jlong handle, jbyteArray msg) {
    return guarded(env, handle, [&](Component& component) { return component.update(read(env, msg)); });
}

JNIEXPORT jbyteArray JNICALL Java_org_sheprd_luau_LuauNative_view(JNIEnv* env, jobject, jlong handle) {
    return guarded(env, handle, [](Component& component) { return component.view(); });
}

} // extern "C"
