# The composer's /resume: a picker of the earlier agent sessions of the
# chat's project (its Git repository and worktrees), which continues the
# one picked as a new chat.
chat-resume-command = Продолжить более раннюю сессию этого проекта
chat-resume-search = Поиск сессий
chat-resume-loading = Поиск сессий этого проекта…
chat-resume-empty = Нет более ранних сессий этого проекта
chat-resume-no-match = Нет подходящих сессий
# $error is why the index of agent sessions could not be read.
chat-resume-failed = Не удалось прочитать сессии: { $error }
# A session the agent gave no title.
chat-resume-untitled = Сессия без названия
# Beside a session a chat already shows: picking it goes to that chat.
chat-resume-open = Открыть
# $count is how many messages the session holds.
chat-resume-messages = { $count ->
    [one] { $count } сообщение
    [few] { $count } сообщения
   *[other] { $count } сообщений
}
# The palette's "Resume a Chat in This Project…" with no chat focused.
chat-resume-needs-chat = Сфокусируйте чат, чтобы возобновить более раннюю сессию его проекта
# The same command where this window cannot start a chat, such as with chats
# turned off or on a host whose sessions this computer does not index.
chat-resume-unavailable = Здесь нельзя начать чат, поэтому сессию нельзя возобновить

