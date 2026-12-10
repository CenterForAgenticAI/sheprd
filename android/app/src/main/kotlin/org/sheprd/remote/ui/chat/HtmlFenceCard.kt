package org.sheprd.remote.ui.chat

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Code
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Web
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.sheprd.model.HtmlFence
import org.sheprd.remote.ui.theme.LocalCodeFontFamily
import org.sheprd.remote.ui.theme.SheprdColors

private enum class HtmlTab { Page, Source }

/**
 * An agent's ```` ```html ```` fence as a card: its title and size, opening
 * full screen on the page (offline, sandboxed) or its source. A fence over
 * [HtmlFence.MAX_PAGE] opens on its source only.
 */
@Composable
internal fun HtmlFenceCard(code: String, onOpenLink: (String) -> Unit) {
    val title = remember(code) { HtmlFence.title(code) ?: "HTML page" }
    val previewable = remember(code) { HtmlFence.previewable(code) }
    val size = remember(code) { HtmlFence.sizeLabel(code) }
    var opened by remember { mutableStateOf<HtmlTab?>(null) }

    Surface(
        color = MaterialTheme.colorScheme.surfaceVariant,
        shape = MaterialTheme.shapes.medium,
        modifier = Modifier
            .fillMaxWidth()
            .clickable { opened = if (previewable) HtmlTab.Page else HtmlTab.Source },
    ) {
        Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Default.Web, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    if (previewable) "HTML page · $size · Tap to open" else "HTML · $size · Too large to preview",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            IconButton(onClick = { opened = HtmlTab.Source }) {
                Icon(Icons.Default.Code, contentDescription = "Show source")
            }
        }
    }

    opened?.let { tab ->
        HtmlFenceDialog(
            title = title,
            code = code,
            previewable = previewable,
            initial = tab,
            onOpenLink = onOpenLink,
            onDismiss = { opened = null },
        )
    }
}

@Composable
private fun HtmlFenceDialog(
    title: String,
    code: String,
    previewable: Boolean,
    initial: HtmlTab,
    onOpenLink: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        HtmlPage(title, code, onOpenLink, onDismiss, previewable, initial)
    }
}

/**
 * A page full screen, sandboxed, beside its source. Without its [code] yet,
 * it shows [waiting] under the same title; [footer] says more below it.
 */
@Composable
internal fun HtmlPage(title: String, code: String?, onOpenLink: (String) -> Unit, onDismiss: () -> Unit, waiting: @Composable () -> Unit, footer: @Composable () -> Unit) {
    HtmlPage(title, code, onOpenLink, onDismiss, remember(code) { code != null && HtmlFence.previewable(code) }, HtmlTab.Page, waiting, footer)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun HtmlPage(
    title: String,
    code: String?,
    onOpenLink: (String) -> Unit,
    onDismiss: () -> Unit,
    previewable: Boolean,
    initial: HtmlTab,
    waiting: @Composable () -> Unit = {},
    footer: @Composable () -> Unit = {},
) {
    var tab by remember { mutableStateOf(initial) }
    // A fence that grew past MAX_PAGE while open only has its source.
    val shown = if (previewable) tab else HtmlTab.Source
    val context = LocalContext.current
    Surface(color = MaterialTheme.colorScheme.surface, modifier = Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onDismiss) { Icon(Icons.Default.Close, contentDescription = "Close") }
                Text(
                    title,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (code != null) {
                    IconButton(onClick = { copyHtml(context, code) }) {
                        Icon(Icons.Default.ContentCopy, contentDescription = "Copy source")
                    }
                }
            }
            if (previewable) {
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)) {
                    HtmlTab.entries.forEachIndexed { index, each ->
                        SegmentedButton(
                            selected = shown == each,
                            onClick = { tab = each },
                            shape = SegmentedButtonDefaults.itemShape(index, HtmlTab.entries.size),
                        ) { Text(each.name) }
                    }
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                when {
                    code == null -> waiting()
                    shown == HtmlTab.Page -> SandboxedPage(code, onOpenLink)
                    else -> HtmlSource(code)
                }
            }
            footer()
        }
    }
}

/**
 * The page with scripts but no network, WebRTC, files, or storage. Only a link the
 * user taps opens outside; script navigations are dropped. It reloads as a
 * streaming fence grows.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun SandboxedPage(code: String, onOpenLink: (String) -> Unit) {
    var loading by remember { mutableStateOf(true) }
    val html = remember(code) { HtmlFence.sandboxed(code) }
    Box(Modifier.fillMaxSize()) {
        AndroidView(
            modifier = Modifier.fillMaxSize(),
            factory = { context ->
                WebView(context).apply {
                    settings.javaScriptEnabled = true
                    settings.blockNetworkLoads = true
                    settings.allowFileAccess = false
                    settings.allowContentAccess = false
                    settings.domStorageEnabled = false
                    settings.setGeolocationEnabled(false)
                    // In every frame too, as a page can make a blank frame and use its WebRTC.
                    if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                        WebViewCompat.addDocumentStartJavaScript(this, HtmlFence.OFFLINE_SCRIPT, setOf("*"))
                    }
                    webViewClient = object : WebViewClient() {
                        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                            val url = request.url
                            val web = url.scheme == "https" || url.scheme == "http"
                            if (request.isForMainFrame && request.hasGesture() && web) {
                                onOpenLink(url.toString())
                            }
                            return true
                        }

                        override fun onPageFinished(view: WebView, url: String?) {
                            loading = false
                        }
                    }
                }
            },
            update = { view ->
                if (view.tag != html) {
                    view.tag = html
                    loading = true
                    view.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
                }
            },
            onRelease = { it.destroy() },
        )
        if (loading) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
    }
}

@Composable
private fun HtmlSource(code: String) {
    Box(
        Modifier
            .fillMaxSize()
            .background(SheprdColors.TerminalBackground)
            .verticalScroll(rememberScrollState())
            .horizontalScroll(rememberScrollState()),
    ) {
        SelectionContainer {
            Text(
                code,
                color = SheprdColors.TerminalForeground,
                fontFamily = LocalCodeFontFamily.current,
                fontSize = 13.sp,
                modifier = Modifier.padding(12.dp),
            )
        }
    }
}

private fun copyHtml(context: Context, code: String) {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    clipboard?.setPrimaryClip(ClipData.newPlainText("HTML", code))
}
