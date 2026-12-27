# Сбои подключения или обслуживания управляющего сокета, который использует
# команда `sheprd <command>` для управления запущенным приложением.
# $path — сокет или именованный канал; $error — слова системы.

error-control-message-size = Запрос или ответ управления превышает { $limit } байт
error-control-no-response = Sheprd закрыл управляющее соединение без ответа
error-control-pipe-foreign = { $path } занят чем-то, кроме Sheprd этого пользователя, поэтому он не используется
error-control-socket-in-use = Другой Sheprd уже обслуживает { $path }
error-control-unavailable = Sheprd не запущен или его управляющий сокет { $path } недоступен: { $error }
error-control-user = Не удалось определить пользователя Windows: { $error }
