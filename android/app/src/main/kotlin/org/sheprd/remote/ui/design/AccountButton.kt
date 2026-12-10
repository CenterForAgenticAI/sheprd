package org.sheprd.remote.ui.design

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import org.sheprd.remote.ui.theme.SheprdTheme

/** What the dot on the person's avatar says of their computers; [label] is read with it. */
enum class AccountLink(val label: String) {
    CONNECTED("All computers connected"),
    CONNECTING("Connecting to a computer"),
    ATTENTION("A computer needs a look"),
}

/** Who uses the app, as their GitHub account names them; [photo] is its picture's address. */
@Immutable
data class AccountPerson(val login: String, val photo: String? = null)

/**
 * The person's GitHub picture, over their initial until it loads or when there is
 * none, or a figure until an account names them, with the dot of [link].
 */
@Composable
fun AccountAvatar(person: AccountPerson?, link: AccountLink, modifier: Modifier = Modifier, size: Dp = Tokens.Size.iconCircle) {
    val initial = person?.login?.firstOrNull { it.isLetterOrDigit() }?.uppercase()
    val dot = when (link) {
        AccountLink.CONNECTED -> Tokens.Status.idle
        AccountLink.CONNECTING -> Tokens.Status.unknown
        AccountLink.ATTENTION -> Tokens.Tone.held
    }.current
    Box(modifier.size(size)) {
        Box(
            modifier = Modifier
                .size(size)
                .clip(CircleShape)
                .background(MaterialTheme.colorScheme.primary),
            contentAlignment = Alignment.Center,
        ) {
            val ink = MaterialTheme.colorScheme.onPrimary
            if (initial != null) {
                Text(initial, color = ink, fontWeight = FontWeight.SemiBold, fontSize = (size.value * 0.42f).sp)
            } else {
                Icon(Icons.Rounded.Person, contentDescription = null, tint = ink, modifier = Modifier.size(size * Tokens.Ratio.tileGlyph))
            }
            if (person?.photo != null) {
                AsyncImage(
                    model = person.photo,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.size(size),
                )
            }
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .size(size * 0.33f)
                .clip(CircleShape)
                .background(MaterialTheme.colorScheme.background)
                .padding(2.dp)
                .clip(CircleShape)
                .background(dot),
        )
    }
}

/** The avatar at the end of each tab's header, which opens the account sheet and, from it, Settings. */
@Composable
fun AccountButton(person: AccountPerson?, link: AccountLink, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier
            .size(Tokens.Size.tapTargetAndroid)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClickLabel = "Open account and settings", onClick = onClick)
            .semantics { contentDescription = "Account and settings. ${link.label}" },
        contentAlignment = Alignment.Center,
    ) {
        AccountAvatar(person, link)
    }
}

@Preview(name = "Account button")
@Composable
private fun AccountButtonPreview() {
    SheprdTheme {
        Row(Modifier.padding(Tokens.Space.xl), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            AccountLink.entries.forEach { AccountButton(AccountPerson("octocat"), it, onClick = {}) }
            AccountButton(null, AccountLink.CONNECTED, onClick = {})
        }
    }
}
