package org.sheprd.remote.data

import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.yield

/**
 * Sends each key's requests one at a time, in the order asked, so a later one
 * that undoes an earlier one always arrives after it. Other keys do not wait.
 */
internal class OrderedRequests(private val scope: CoroutineScope) {
    private val turns = ConcurrentHashMap<String, Mutex>()

    fun launch(key: String, request: suspend () -> Unit): Job {
        val turn = turns.computeIfAbsent(key) { Mutex() }
        // Undispatched, so each takes its place in the line before this returns; the mutex is first come, first served.
        return scope.launch(start = CoroutineStart.UNDISPATCHED) {
            turn.withLock {
                // Off the caller's thread, which is the UI's, and onto the scope's.
                yield()
                request()
            }
        }
    }
}
