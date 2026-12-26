package org.sheprd.github

/** Pull requests kept that were read by address. */
internal const val MENTIONED_PULLS_KEPT = 256

/**
 * These pull requests, by lowercased id, with [found]. Past the limit only
 * those in [shown] stay, the chat's on screen: its merged ones are not read
 * again, so dropping them would lose their title and color.
 */
fun Map<String, GitHubPullSummary>.keeping(found: List<GitHubPullSummary>, shown: List<GitHubPullSummary>): Map<String, GitHubPullSummary> {
    val next = this + found.associateBy { it.id.lowercase() }
    if (next.size <= MENTIONED_PULLS_KEPT) return next
    val ids = shown.mapTo(HashSet()) { it.id.lowercase() }
    return next.filterKeys { it in ids }
}
