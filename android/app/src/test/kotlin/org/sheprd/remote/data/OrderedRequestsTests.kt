package org.sheprd.remote.data

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class OrderedRequestsTests {
    @Test
    fun `an undo waits for the slow request it undoes, and another computer does not`() = runBlocking {
        val sent = java.util.Collections.synchronizedList(mutableListOf<String>())
        val requests = OrderedRequests(CoroutineScope(Dispatchers.Default))
        val slow = CompletableDeferred<Unit>()

        val read = requests.launch("studio") { slow.await(); sent += "read" }
        val undo = requests.launch("studio") { sent += "unread" }
        requests.launch("laptop") { sent += "laptop" }.join()
        assertEquals(listOf("laptop"), sent.toList())

        slow.complete(Unit)
        joinAll(read, undo)
        assertEquals(listOf("laptop", "read", "unread"), sent.toList())
    }

    @Test
    fun `requests to one computer keep the order asked`() = runBlocking {
        val sent = java.util.Collections.synchronizedList(mutableListOf<Int>())
        val requests = OrderedRequests(CoroutineScope(Dispatchers.Default))
        (1..200).map { n -> requests.launch("studio") { sent += n } }.joinAll()
        assertEquals((1..200).toList(), sent.toList())
    }

    @Test
    fun `a request never runs on the thread that asks`() = runBlocking {
        val caller = Thread.currentThread()
        var ran: Thread? = null
        OrderedRequests(CoroutineScope(Dispatchers.Default)).launch("studio") { ran = Thread.currentThread() }.join()
        assertNotEquals(caller, ran)
    }
}
