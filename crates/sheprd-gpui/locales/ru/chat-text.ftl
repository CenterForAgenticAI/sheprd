# Durations and turn summaries in agent chats.

# How long something took, in the largest units: "950ms", "12s", "3m 4s",
# "1h 2m".
chat-text-milliseconds = { $ms } мс
chat-text-seconds = { $seconds } с
chat-text-minutes = { $minutes } мин { $seconds } с
chat-text-hours = { $hours } ч { $minutes } мин

# How an agent's turn ended, after its answer. $duration is how long it
# took, such as "12s".
chat-text-turn-done = Работал { $duration }
chat-text-turn-cancelled = Отменено через { $duration }
chat-text-turn-limit = Остановлено по лимиту через { $duration }
chat-text-turn-refused = Отказано через { $duration }
chat-text-turn-failed = Не удалось через { $duration }
chat-text-turn-other = Завершено через { $duration }
chat-text-hours-ago = { $hours } ч { $minutes } мин назад
chat-text-turn-time = { $turn } · { $time }
# The same with the tokens the turn used. $turn is one of the lines above;
# $input, $output, and $thought are counts such as "3.2k".
chat-text-turn-tokens = { $turn } · { $input } вход · { $output } выход
chat-text-turn-tokens-thinking = { $turn } · { $input } вход · { $output } выход · { $thought } мышления
chat-text-turn-model = { $model } · { $turn }
