# Сервер VS Code, к которому приложение подключается или запускает
# для вкладок кода.

# $status — как завершился процесс, словами системы.
error-code-server-exited = VS Code остановился ({ $status }).
error-code-server-no-data-dir = Нет папки для данных приложения. Задайте HOME.
error-code-server-no-free-port = Не удалось найти свободный порт для VS Code.
# $status — код состояния HTTP, например 404.
error-code-server-not-server = Этот адрес не сервер VS Code (HTTP { $status }).
error-code-server-port-check = Не удалось проверить порт { $port } на 127.0.0.1.
# `port` — ключ конфига в таблице [code].
error-code-server-port-taken = Порт { $port } на 127.0.0.1 занят другой программой. Закройте её или удалите `port` в [code] из config-gpui.local.toml, чтобы выбрать другой; тогда VS Code запустится без настроек, сохранённых для этого порта.
error-code-server-silent = VS Code не ответил в течение { $seconds } секунд.
# $program — путь программы, которая не запустилась.
error-code-server-spawn = Не удалось запустить { $program }.
# $status — код состояния HTTP, например 500.
error-code-server-status = Сервер VS Code ответил HTTP { $status }.
error-code-server-token-file = Не удалось использовать файл токена VS Code { $path }.
error-code-server-token-random = Не удалось создать токен соединения VS Code.
# ?tkn= — часть адреса, несущая токен.
error-code-server-token-refused = Сервер отклонил токен соединения. Используйте адрес, который он печатает, с его ?tkn=.
# $address — хост и порт сервера. $reason — почему ответа не было.
error-code-server-unreachable = { $reason ->
    [refused] Соединение отклонено на { $address }.
    [timeout] Нет ответа в течение 3 секунд на { $address }.
    [unknown-host] Неизвестный хост на { $address }.
   *[other] Нет соединения на { $address }.
}
error-code-server-watch = Не удалось следить за процессом VS Code.
error-code-server-worker = Не удалось запустить рабочий процесс VS Code.
