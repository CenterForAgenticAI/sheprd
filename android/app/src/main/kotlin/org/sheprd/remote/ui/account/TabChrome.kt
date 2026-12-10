package org.sheprd.remote.ui.account

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.design.AccountButton
import org.sheprd.remote.ui.design.AccountLink
import org.sheprd.remote.ui.design.AccountPerson

/**
 * What the phone layout adds around a tab: the bar floating over its list, whose
 * [bottomInset] the list leaves free, and the avatar for its header. The split
 * layout has its rail instead, so a tab keeps its own New button there.
 */
@Immutable
internal data class TabChrome(
    val bottomInset: Dp = 0.dp,
    val person: AccountPerson? = null,
    val link: AccountLink = AccountLink.CONNECTED,
    /** Opens the account sheet; null where Settings has a place of its own. */
    val onOpenAccount: (() -> Unit)? = null,
) {
    /** Whether the floating bar carries New Workspace, so a header does not repeat it. */
    val floats: Boolean get() = onOpenAccount != null
}

internal val LocalTabChrome = compositionLocalOf { TabChrome() }

/** The avatar a tab's header ends with on a phone; nothing in the split layout. */
@Composable
internal fun TabAccountButton() {
    val chrome = LocalTabChrome.current
    chrome.onOpenAccount?.let { AccountButton(chrome.person, chrome.link, onClick = it) }
}
