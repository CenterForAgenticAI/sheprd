# The title bar: travel through the window's history, the sidebar toggle,
# the account button, and the window controls Linux and Windows draw.

titlebar-back = Назад
titlebar-forward = Вперёд
titlebar-back-to = Назад: { $target }
titlebar-forward-to = Вперёд: { $target }
# The button that shows or hides the sidebar, as a screen reader names it.
titlebar-sidebar = Боковая панель
# The button that shows or hides the details pane beside the terminals.
titlebar-details = Подробности
# The account picture's button; the second while an account needs signing
# in again.
titlebar-accounts = Аккаунты
titlebar-accounts-attention = Аккаунты, требуется внимание
titlebar-minimize = Свернуть
titlebar-maximize = Развернуть
# Maximize's name while the window is maximized.
titlebar-restore = Восстановить
titlebar-close = Закрыть
# Beside the Git button: the branch has commits and no pull request yet.
titlebar-unopened = { $commits ->
        [one] { $commits } коммит без PR
        [few] { $commits } коммита без PR
       *[other] { $commits } коммитов без PR
    }
# A worktree build's banner: the pull request its branch belongs to.
titlebar-pull-request = PR #{ $number }
# The clickable chip showing the issue, pull request, or task the active space
# or tab was created from; $identifier is its number or ID (such as "#377") and
# $title is its title.
titlebar-origin-tooltip = Создано из { $identifier }: { $title }
titlebar-origin-tooltip-id = Создано из { $identifier }
