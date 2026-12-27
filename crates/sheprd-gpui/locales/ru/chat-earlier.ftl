# The header over the turns a conversation brought when it was continued in
# this chat, such as a terminal agent's. It opens and folds them.
chat-earlier-show = { $count ->
    [one] Показать { $count } более ранний ход
    [few] Показать { $count } более ранних хода
   *[other] Показать { $count } более ранних ходов
}
chat-earlier-hide = { $count ->
    [one] Скрыть { $count } более ранний ход
    [few] Скрыть { $count } более ранних хода
   *[other] Скрыть { $count } более ранних ходов
}

