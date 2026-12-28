package org.sheprd.remote.ui.chat

import android.util.LruCache
import org.sheprd.fleetlog.FleetLogNative
import org.sheprd.model.AutomaticUpdate

/** Reads Sheprd's updates through the Rust library, keeping what it read. */
internal object AutomaticUpdates {
    private val read = LruCache<String, AutomaticUpdate>(256)

    /** The update [text] is, or null: then it shows as it is written. */
    fun of(text: String): AutomaticUpdate? {
        if (!AutomaticUpdate.mayBe(text)) return null
        read.get(text)?.let { return it }
        return AutomaticUpdate.read(FleetLogNative.call(AutomaticUpdate.request(text)))?.also { read.put(text, it) }
    }
}
