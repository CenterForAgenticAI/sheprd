# Разветвление: один промпт отправляется нескольким агентам, каждому в своё
# новое рабочее дерево, затем дорожки сравниваются и одна оставляется.
# Дорожка — рабочее дерево одного агента.

fan-out-title = Разослать промпт
# $repo — имя репозитория, $host — устройство, на котором он находится.
fan-out-subtitle = { $repo } на { $host }
# $base — ветка, от которой создаются рабочие деревья.
fan-out-intro = Каждый агент получит собственное новое рабочее дерево от { $base }, а затем тот же промпт.
fan-out-looking = Поиск установленных агентов...
fan-out-no-agents = На { $host } не установлен ни один поддерживаемый агент.
# Выбрано $picked агентов из не более чем $max.
fan-out-agents = Агенты · { $picked } из { $max }
# $agents — имена агентов через запятую.
fan-out-not-installed = Не установлены на { $host }: { $agents }
fan-out-spread = Распределить агентов по хостам
fan-out-most-room = На { $host } больше всего места
fan-out-start-agent = Запустить агента
fan-out-start-agents = Запустить агентов: { $lanes }
fan-out-start-agents-hosts = Запустить агентов: { $lanes } на хостах: { $hosts }
fan-out-send-prompt = Отправить промпт
# Почему нельзя нажать «Запустить».
fan-out-not-ready-agents = Ожидание списка агентов
fan-out-not-ready-prompt = Напишите промпт
fan-out-not-ready-pick = Выберите хотя бы одного агента
fan-out-unscriptable = { $host } недоступен для сценария
fan-out-moved = Это рабочее пространство переместилось в другой репозиторий с момента открытия разветвления

# Промпт в кавычках, пока дорожки запускаются и сравниваются.
fan-out-quoted-prompt = «{ $prompt }»
fan-out-closing-keeps-going = Закрытие этого диалога не остановит запуск.
fan-out-starting = Запуск...
fan-out-compare-hint = Оставьте предпочитаемую дорожку, чтобы удалить остальные, или забудьте разветвление, чтобы оставить каждое рабочее дерево как есть.
fan-out-keep-ellipsis = Оставить...
fan-out-confirm =
    { $others ->
        [1] Удаляет другое рабочее дерево и его незакоммиченные изменения. Его ветка останется, вместе с коммитами.
       *[other] Удаляет другие рабочие деревья ({ $others }) и их незакоммиченные изменения. Их ветки останутся, вместе с коммитами.
    }
fan-out-remove-others =
    { $others ->
        [1] Удалить ещё { $others }
       *[other] Удалить остальные ({ $others })
    }
fan-out-removing = Удаление...
fan-out-open = Открыть
fan-out-keep = Оставить
fan-out-forget = Забыть
fan-out-cancel = Отмена
fan-out-back = Назад
# Работа продолжится; закрытие только скрывает её.
fan-out-hide = Скрыть
fan-out-close = Закрыть

# Состояние дорожки. $status — одно из этих или состояние агента, $host —
# устройство, на котором она выполняется.
fan-out-lane-elsewhere = { $status } · { $host }
fan-out-lane-waiting = Ожидание
fan-out-lane-setting-up = Настройка хоста
fan-out-lane-creating-worktree = Создание рабочего дерева
fan-out-lane-starting-agent = Запуск агента
fan-out-lane-prompting = Отправка промпта
fan-out-lane-prompted = Промпт отправлен
fan-out-lane-stopped = Остановлено
fan-out-lane-never-started = Не запускалось
fan-out-lane-interrupted-creating = Прервано во время создания рабочего дерева; ветка могла быть создана
fan-out-lane-interrupted-created = Прервано до запуска агента
fan-out-lane-interrupted-starting = Прервано при запуске агента; он может всё ещё работать
fan-out-lane-interrupted-prompting = Прервано при отправке промпта; он мог не дойти
# $path — где находится её рабочее дерево.
fan-out-lane-lost = { $host } — не тот демон, что раньше, или здесь недоступен для сценария; его рабочее дерево осталось в { $path }
fan-out-lane-not-found = Рабочее пространство дорожки не отображается на её хосте в её ветке; оно могло исчезнуть или быть переиспользовано. Дождитесь подключения хоста или нажмите «Забыть».
fan-out-prompt-lost = Промпт был слишком длинным, чтобы сохранить его, поэтому прерванные дорожки нельзя завершить здесь.
# Что делает агент сравниваемой дорожки.
fan-out-agent-idle = Бездействует
fan-out-agent-working = Работает
fan-out-agent-blocked = Нужен ввод
fan-out-agent-done = Готово
fan-out-agent-unknown = Неизвестно
fan-out-agent-offline = Хост не в сети
fan-out-agent-closed = Закрыто

# Изменения дорожки. Приложение соединяет их через " · " после +добавлено −удалено.
fan-out-no-changes = Изменений пока нет
fan-out-diff-files =
    { $count ->
        [one] { $count } файл
        [few] { $count } файла
       *[other] { $count } файлов
    }
fan-out-diff-untracked = неотслеживаемых: { $count }
fan-out-diff-commits =
    { $count ->
        [one] { $count } коммит
        [few] { $count } коммита
       *[other] { $count } коммитов
    }
fan-out-reading-changes = Чтение изменений...
# $changes — последние изменения дорожки; $reason — почему их не удалось прочитать снова.
fan-out-changes-stale = { $changes } · не обновлено: { $reason }
fan-out-changes-unread = Изменения не прочитаны: { $reason }
# $count рабочих деревьев; $error — причина первого.
fan-out-not-removed =
    { $count ->
        [one] Не удалось удалить { $count } рабочее дерево: { $error }
        [few] Не удалось удалить { $count } рабочих дерева: { $error }
       *[other] Не удалось удалить { $count } рабочих деревьев: { $error }
    }

# Короткие уведомления поверх терминала.
fan-out-restored = Разветвление восстановлено. Сравните его из меню рабочего пространства.
fan-out-interrupted =
    { $lanes ->
        [one] Разветвление было прервано: { $lanes } дорожка требует внимания. Проверьте её из меню рабочего пространства.
       *[other] Разветвление было прервано: дорожек требуют внимания: { $lanes }. Проверьте их из меню рабочего пространства.
    }
fan-out-prompted =
    { $total ->
        [one] Разветвление: промпт отправлен { $running } из { $total } агента. Сравните их из меню рабочего пространства.
        [few] Разветвление: промпты отправлены { $running } из { $total } агентов. Сравните их из меню рабочего пространства.
       *[other] Разветвление: промпты отправлены { $running } из { $total } агентов. Сравните их из меню рабочего пространства.
    }
fan-out-kept = Одна дорожка оставлена; остальные удалены
