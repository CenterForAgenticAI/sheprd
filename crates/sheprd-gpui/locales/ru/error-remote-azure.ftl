# Виртуальные машины Azure и песочницы Container Apps как облачные устройства.
# $detail — текст от Azure (или Azure CLI), сохраняется как есть; $error —
# причина сбоя.

error-remote-azure-missing-subscription = Azure нужен идентификатор подписки. Укажите его в Настройки > Облачные устройства.
error-remote-azure-missing-credentials = Azure нужны учётные данные (секрет клиента или вход через Azure CLI).
error-remote-azure-authentication = Не удалось выполнить аутентификацию в Azure: { $detail }
error-remote-azure-forbidden = Azure отказал в доступе: { $detail }
# $code — код состояния HTTP, например 500.
error-remote-azure-status = API Azure вернул HTTP { $code }: { $detail }
error-remote-azure-network = Сетевой запрос к Azure не удался или превысил время ожидания: { $error }
error-remote-azure-read = Не удалось прочитать ответ Azure в пределах лимита размера/времени.
error-remote-azure-size = Ответ Azure превысил лимит размера.
error-remote-azure-json = Некорректный JSON-ответ от Azure.
error-remote-azure-header = Некорректный HTTP-заголовок от Azure.
error-remote-azure-vm = Ошибка виртуальной машины Azure: { $detail }
error-remote-azure-deleted = Виртуальная машина Azure была удалена.
error-remote-azure-start-timeout = Виртуальная машина Azure не стала готова в течение 10 минут.
error-remote-azure-sandbox = Ошибка песочницы Azure: { $detail }
error-remote-azure-sandbox-deleted = Песочница Azure была удалена.
error-remote-azure-sandbox-timeout = Песочница Azure не стала готова в течение 5 минут.
error-remote-azure-delete-timeout = Azure не завершил удаление машины в течение 10 минут.
error-remote-azure-stream = Поток оболочки песочницы Azure завершился с ошибкой.
error-remote-azure-stream-header = Некорректный заголовок потока оболочки песочницы Azure.
error-remote-azure-stream-closed = Поток оболочки песочницы Azure закрылся до завершения команды.
error-remote-azure-stream-message = Поток оболочки песочницы Azure отправил данные, которые это приложение не понимает.
error-remote-azure-tls = Не удалось настроить TLS для потока оболочки песочницы Azure.
error-remote-azure-executable = Не удалось найти исполняемый файл этого приложения для проксирования оболочки песочницы.
error-remote-azure-cancelled = Отменено.
error-remote-azure-gateway = Azure вернул данные подключения по SSH, которые это приложение не понимает.
error-remote-azure-ssh-missing = Для устройств Azure нужны ssh и ssh-keygen в PATH; один из них не удалось запустить.
error-remote-azure-ssh-keygen = Не удалось сгенерировать SSH-ключ устройства Azure.
error-remote-azure-az-missing = Azure CLI (az) не найден в PATH.
error-remote-azure-az-failed = Команда Azure CLI завершилась с ошибкой: { $detail }
error-remote-azure-process = Не удалось запустить команду для подключения к машине.
error-remote-azure-storage = Не удалось обновить сохранённые учётные данные Azure: { $error }
# $id — идентификатор машины в Azure.
error-remote-azure-save-device = Не удалось сохранить облачное устройство { $id }: { $error }
error-remote-azure-account = Учётная запись Azure в настройках не совпадает с этим сохранённым устройством.
error-remote-azure-not-running = Машина Azure не запущена; при подключении к ней она будет запущена.
# В Azure нет запрошенного размера машины с таким приоритетом или в таком регионе.
error-remote-azure-sku-not-available = В Azure нет доступной ёмкости для этого размера: { $detail }
