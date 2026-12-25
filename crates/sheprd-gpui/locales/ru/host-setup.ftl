# Настройка всех остальных хостов как на этом компьютере в отдельном окне:
# herdr-core, sheprd-acp для чатов, агенты кодинга, которые есть на этом
# компьютере, и репозитории, которые это окно здесь показывает. $host — имя
# устройства в боковой панели; $agent — название продукта агента кодинга,
# например Claude Code.

host-setup-title = Настроить все хосты
host-setup-installing-title = Настройка хостов
host-setup-sign-in-title = Войдите на каждом хосте
host-setup-done-title = Хосты настроены

host-setup-reading-local = Чтение того, что есть на этом компьютере…
# $read и $total — количество хостов.
host-setup-reading-hosts = Прочитано хостов: { $read } из { $total }…
# $agents — названия продуктов агентов; $repos — количество репозиториев.
host-setup-from-local = Как на этом компьютере: { $agents } и { $repos ->
    [one] { $repos } репозиторий
   *[other] репозиториев: { $repos }
}.
host-setup-from-local-no-agents = Как на этом компьютере: { $repos ->
    [one] { $repos } репозиторий
   *[other] репозиториев: { $repos }
}. На нём нет агента кодинга, которого это окно устанавливает.
host-setup-no-hosts = Нет других хостов для настройки. Сначала добавьте или включите устройство.
host-setup-note = Отмеченные элементы устанавливаются на каждом хосте без запроса. Агенты, которым нужен вход, попросят выполнить его после установки — по одному хосту за раз. Закрытие этого окна остановит настройку.

host-setup-reading = Чтение…
# $error — почему хост не удалось прочитать, словами системы или SSH.
host-setup-read-failed = Не удалось прочитать: { $error }
host-setup-host-ready = Всё уже есть
host-setup-have = Установлено

# Названия элементов в списке хоста.
host-setup-item-core = herdr-core
host-setup-item-chats = Чаты (sheprd-acp)

# Как элемент будет установлен — подпись рядом.
host-setup-method-pinned = Закреплённая сборка Sheprd
host-setup-method-bundled = Сборка из этого Sheprd
host-setup-method-mise = Через mise
host-setup-method-installer = Через собственный установщик
host-setup-method-npm = Через npm
host-setup-method-clone = git clone в ту же папку

# Почему элемент нельзя установить на хосте.
host-setup-need-curl = Нужен curl на хосте
host-setup-need-node = Нужен Node.js (npm) или mise на хосте
host-setup-need-git = Нужен git на хосте
host-setup-need-folder = Эта папка там уже занята чем-то другим
host-setup-unsupported = Этот хост не может это установить

host-setup-progress-waiting = Ожидание…
host-setup-progress-running = Установка…
host-setup-progress-done = Установлено

# $count — сколько элементов отмечено по всем хостам.
host-setup-install = { $count ->
    [one] Установить { $count } элемент
    [few] Установить { $count } элемента
   *[other] Установить { $count } элементов
}
host-setup-continue = Продолжить
host-setup-cancel = Отмена
host-setup-close = Закрыть

# $index и $total — количество входов.
host-setup-sign-in-count = Вход { $index } из { $total }
host-setup-sign-in-heading = { $agent } на { $host }
host-setup-sign-in-asked = Откройте вход, чтобы выполнить это на { $host }. Там будет ссылка или код, который нужно подтвердить на этом компьютере.
host-setup-sign-in-waiting = Завершите вход в { $agent } во вкладке на { $host } в главном окне, затем нажмите здесь «Вход выполнен».
host-setup-sign-in-checking = Проверка…
host-setup-sign-in-not-yet = На { $host } ещё нет входа в { $agent }.
host-setup-open = Открыть вход
host-setup-check = Вход выполнен
host-setup-skip = Пропустить
host-setup-skip-host = Пропустить этот хост
# Рабочее пространство, которое открывает вход на хосте, где его нет.
host-setup-workspace = Настройка
# Подсказка в главном окне после того, как там открылась вкладка входа.
host-setup-sign-in-opened = Войдите в { $agent } на { $host } здесь, затем нажмите «Вход выполнен» в окне «Настроить все хосты».
host-setup-sign-in-not-opened = Не удалось открыть вход на { $host }. Установлен ли там herdr-core и подключён ли он?

# $installed, $failed, $signed и $skipped — количество элементов и входов.
host-setup-done-body = { $installed ->
    [one] Установлен { $installed } элемент
   *[other] Установлено элементов: { $installed }
}, ошибок: { $failed }. { $signed ->
    [one] Выполнен { $signed } вход
   *[other] Выполнено входов: { $signed }
}, пропущено: { $skipped }.
# $item — что не удалось установить; $error — почему.
host-setup-done-failure = { $host }: { $item }: { $error }
# Хост, который настройка не смогла прочитать, поэтому ничего там не настроила.
host-setup-done-unread = { $host }: не удалось прочитать, поэтому ничего не настроено: { $error }
host-setup-local-failed = Не удалось прочитать этот компьютер: { $error }
