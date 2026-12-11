package org.sheprd.model

/**
 * An agent's ```` ```sheprd-luau ```` fence: a Luau component the chat runs
 * in a sandbox and draws in place of its source.
 */
object ComponentFence {
    const val LANGUAGE: String = "sheprd-luau"

    /** Bytes of a component's source; a longer one stays code, as on the desktop. */
    const val MAX_SOURCE: Int = 32 * 1024

    /** Whether [block] runs: one still streaming stays code until its fence closes. */
    fun runs(block: MarkdownBlock.Code): Boolean =
        block.closed && block.language == LANGUAGE && block.text.toByteArray().size <= MAX_SOURCE
}
