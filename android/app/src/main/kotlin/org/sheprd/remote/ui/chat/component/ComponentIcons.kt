package org.sheprd.remote.ui.chat.component

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ArrowForward
import androidx.compose.material.icons.automirrored.rounded.CallMerge
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.StickyNote2
import androidx.compose.material.icons.rounded.AccountTree
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Adjust
import androidx.compose.material.icons.rounded.AltRoute
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Coffee
import androidx.compose.material.icons.rounded.CollectionsBookmark
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Difference
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.MicOff
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Navigation
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.NotificationsOff
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.PanTool
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Psychology
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Smartphone
import androidx.compose.material.icons.rounded.SpaceBar
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarOutline
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.Tab
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material.icons.rounded.UnfoldLess
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.material.icons.rounded.VerticalSplit
import androidx.compose.material.icons.rounded.ZoomIn
import androidx.compose.ui.graphics.vector.ImageVector

/**
 * The desktop's icon names (`assets/icons`) as the Material symbols this app
 * draws, or null for one with no counterpart, such as a brand's mark.
 */
internal fun componentIcon(name: String): ImageVector? = when (name) {
    "arrow-left" -> Icons.AutoMirrored.Rounded.ArrowBack
    "arrow-right" -> Icons.AutoMirrored.Rounded.ArrowForward
    "arrow-up" -> Icons.Rounded.ArrowUpward
    "automations" -> Icons.Rounded.Bolt
    "bell" -> Icons.Rounded.Notifications
    "bell-off" -> Icons.Rounded.NotificationsOff
    "brain" -> Icons.Rounded.Psychology
    "chart" -> Icons.Rounded.BarChart
    "chat" -> Icons.Rounded.ChatBubbleOutline
    "check" -> Icons.Rounded.Check
    "chevron-down" -> Icons.Rounded.KeyboardArrowDown
    "chevron-left" -> Icons.Rounded.ChevronLeft
    "chevron-right" -> Icons.Rounded.ChevronRight
    "chevron-up" -> Icons.Rounded.KeyboardArrowUp
    "close" -> Icons.Rounded.Close
    "code" -> Icons.Rounded.Code
    "coffee" -> Icons.Rounded.Coffee
    "coffee-full" -> Icons.Rounded.Coffee
    "collapse-all" -> Icons.Rounded.UnfoldLess
    "computer" -> Icons.Rounded.Computer
    "copy" -> Icons.Rounded.ContentCopy
    "cpu" -> Icons.Rounded.Memory
    "devices" -> Icons.Rounded.Devices
    "diff-split" -> Icons.Rounded.Difference
    "diff-unified" -> Icons.Rounded.Difference
    "download" -> Icons.Rounded.Download
    "error" -> Icons.Rounded.Error
    "expand-all" -> Icons.Rounded.UnfoldMore
    "external" -> Icons.AutoMirrored.Rounded.OpenInNew
    "fan-out" -> Icons.Rounded.AltRoute
    "file" -> Icons.Rounded.Description
    "git-branch" -> Icons.Rounded.AccountTree
    "globe" -> Icons.Rounded.Public
    "hand" -> Icons.Rounded.PanTool
    "issue" -> Icons.Rounded.Adjust
    "keyboard" -> Icons.Rounded.Keyboard
    "library" -> Icons.Rounded.CollectionsBookmark
    "link" -> Icons.Rounded.Link
    "lock" -> Icons.Rounded.Lock
    "mic" -> Icons.Rounded.Mic
    "mic-off" -> Icons.Rounded.MicOff
    "more" -> Icons.Rounded.MoreHoriz
    "note" -> Icons.AutoMirrored.Rounded.StickyNote2
    "pass" -> Icons.Rounded.CheckCircle
    "pause" -> Icons.Rounded.Pause
    "pencil" -> Icons.Rounded.Edit
    "phone" -> Icons.Rounded.Smartphone
    "play" -> Icons.Rounded.PlayArrow
    "plug" -> Icons.Rounded.Extension
    "plus" -> Icons.Rounded.Add
    "pull-request" -> Icons.AutoMirrored.Rounded.CallMerge
    "pulse" -> Icons.Rounded.MonitorHeart
    "refresh" -> Icons.Rounded.Refresh
    "search" -> Icons.Rounded.Search
    "sessions" -> Icons.Rounded.Layers
    "settings" -> Icons.Rounded.Settings
    "shield" -> Icons.Rounded.Shield
    "sparkles" -> Icons.Rounded.AutoAwesome
    "split" -> Icons.Rounded.VerticalSplit
    "star" -> Icons.Rounded.StarOutline
    "star-full" -> Icons.Rounded.Star
    "steer" -> Icons.Rounded.Navigation
    "stop" -> Icons.Rounded.Stop
    "tabs" -> Icons.Rounded.Tab
    "terminal" -> Icons.Rounded.Terminal
    "theme" -> Icons.Rounded.Palette
    "trash" -> Icons.Rounded.Delete
    "user" -> Icons.Rounded.Person
    "waveform" -> Icons.Rounded.GraphicEq
    "whitespace" -> Icons.Rounded.SpaceBar
    "zoom" -> Icons.Rounded.ZoomIn
    else -> null
}
