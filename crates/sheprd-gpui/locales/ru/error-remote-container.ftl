# Локальные контейнеры Docker или Podman как облачные устройства. $engine —
# программа, docker или podman. $name — имя контейнера или тома.
# [container] — таблица конфигурации; engine и max_containers — её ключи.

error-remote-container-no-engine = Не найдены ни docker, ни podman. Установите один из них или задайте [container] engine.
error-remote-container-spawn = Не удалось запустить { $engine }.
# $action — команда движка, которая завершилась с ошибкой, например pull или inspect;
# $detail — конец вывода ошибки самого движка.
error-remote-container-failed = { $engine } { $action } завершился с ошибкой: { $detail }
error-remote-container-timeout = { $engine } { $action } не завершился вовремя.
error-remote-container-gone = Контейнер { $name } больше не существует.
error-remote-container-suspended = Контейнер { $name } остановлен. Переподключитесь, чтобы запустить его снова.
error-remote-container-name-taken = Контейнер или том с именем { $name } уже существует; попробуйте ещё раз, чтобы получить другое имя.
error-remote-container-not-ours = { $name } в движке не был создан Sheprd для этого устройства, поэтому его не тронули.
# $count — лимит [container] max_containers.
error-remote-container-limit = { $count ->
   [few] Уже запущено { $count } контейнера — это максимум, разрешённый [container] max_containers. Сначала удалите один из них.
   *[other] Уже запущено { $count } контейнеров — это максимум, разрешённый [container] max_containers. Сначала удалите один из них.
}
error-remote-container-cancelled = Отменено.
error-remote-container-build-context = Не удалось записать контекст сборки образа.
# $image — имя образа в движке.
error-remote-container-image-not-ours = Образ { $image } не был собран Sheprd, поэтому его не тронули.
