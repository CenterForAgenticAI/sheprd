chat-rail-context = Контекст
chat-rail-sections = Разделы
chat-rail-show = Показать боковую панель
chat-rail-hide = Скрыть боковую панель
# Pull request, над которыми агент работал или которые читал, кроме PR ветки
# checkout чата.
chat-rail-mentioned = Упомянуто
chat-rail-worktree-panels = Панели рабочего дерева
chat-rail-automations = Автоматизации
chat-rail-automations-attached-heading = В этой вкладке
chat-rail-automations-scheduled-heading = По расписанию
chat-rail-automations-this-tab = эта вкладка
chat-rail-automations-this-worktree = это рабочее дерево
chat-rail-automations-all-prs = все PR
chat-rail-automations-scope-agent = агент
chat-rail-automations-scope-worktree = рабочее дерево
chat-rail-automations-scope-pr = PR
chat-rail-automations-scope-global = глобально
chat-rail-automations-running = выполняется: { $count }
chat-rail-automations-paused = приостановлено
chat-rail-automations-starting = запуск
chat-rail-automations-running-state = выполняется
chat-rail-automations-passed = успешно
chat-rail-automations-prompted = отправлено агенту
chat-rail-automations-failed = ошибка
chat-rail-automations-step = { $current }/{ $total }
chat-rail-agent-panels = Панели агентов
chat-rail-source-agent = агент
chat-rail-source-worktree = рабочее дерево
chat-rail-source-automation = автоматизация
chat-rail-drag-hint = Перетаскивайте заголовки, чтобы менять порядок
chat-rail-reset-order = Сбросить порядок
chat-rail-empty-title = Здесь пока ничего нет
chat-rail-copied = Скопировано в буфер обмена
chat-rail-copied-text = Скопировано: { $text }
chat-rail-checks-passed = пройдено { $passed } из { $total } проверок
chat-rail-checks-more = ещё { $count }
chat-rail-check-timed-out = превышено время ожидания
chat-rail-check-cancelled = отменено
chat-rail-check-steps-loading = Загрузка шагов…
chat-rail-check-steps-unavailable = Шаги недоступны
chat-rail-check-log = Журнал
chat-rail-check-fix = Исправить в чате
chat-rail-sent = Отправлено агенту
chat-rail-send-failed = Не удалось отправить: { $error }
chat-rail-send-confirm = Отправить это агенту как ваше сообщение?
chat-rail-send-go = Отправить
chat-rail-send-cancel = Отмена
# Кнопка раздела Pull requests для собственного pull request ветки, когда он
# готов: она сливает его или добавляет в очередь слияния его базовой ветки.
chat-rail-merge-now = Слить сейчас
chat-rail-merge-queue = Добавить в очередь слияния
# Почему «Слить сейчас» недоступна. $base — базовая ветка, например main.
chat-rail-merge-why-draft = Черновик
chat-rail-merge-why-conflicts = Конфликты с { $base }
chat-rail-merge-why-behind = Отстаёт от { $base }
chat-rail-merge-why-failed = { $count ->
    [one] { $count } проверка с ошибкой
    [few] { $count } проверки с ошибкой
   *[other] { $count } проверок с ошибкой
}
chat-rail-merge-why-blocked = Заблокировано правилами ветки
chat-rail-merge-why-unknown = Ожидание, пока GitHub проверит возможность слияния
# «Слить когда готово»: приложение сливает pull request, как только это возможно,
# по пути прося агента чата исправить неудачные проверки и конфликты.
chat-rail-auto-merge = Слить когда готово
chat-rail-auto-merge-on = Сливается когда готово ✕
chat-rail-auto-merge-stopped = Автослияние остановлено ✕
chat-rail-auto-merge-fix-checks = Неудачные проверки отправлены агенту
chat-rail-auto-merge-fix-conflicts = Агента попросили разрешить конфликты
chat-rail-auto-merge-fix-behind = Агента попросили подтянуть базовую ветку
chat-rail-auto-merge-merging = Готово: слияние
chat-rail-auto-merge-refused = GitHub отклонил слияние: { $error }
chat-rail-auto-merge-gave-up = Остановлено после исправлений: { $count }, всё ещё нужно одно
chat-rail-merge-confirm = Подтвердите слияние #{ $number }
chat-rail-merge-running = Слияние…
chat-rail-merge-not-ready = Не готово к слиянию: нужны пройденные проверки и отсутствие конфликтов
chat-rail-merge-started = Слияние { $url }
chat-rail-merge-checking = Проверка { $url } перед слиянием
chat-rail-merge-failed = Не удалось слить: { $error }
# Раздел рейла для чата на ветке по умолчанию репозитория: $branch — её имя,
# например main.
chat-rail-main-ci = CI в { $branch }
chat-rail-main-ci-none = Нет проверок
chat-rail-main-ci-failed = с ошибкой: { $count }
chat-rail-main-ci-running = выполняется: { $count }
chat-rail-main-ci-passed = пройдено { $passed }/{ $total }
# Имя того же раздела в меню «Разделы» рейла.
chat-rail-main-ci-section = CI в ветке по умолчанию
# Только вердикт, когда перечисленные проверки его не объясняют (проверок
# больше, чем прочитано, или обязательные ещё не сообщены).
chat-rail-main-ci-partial = { $verdict ->
    [failed] Ошибка
    [running] Выполняется
   *[passed] Пройдено
}

# Что было отправлено в этом чате: картинки, файлы, страницы и ссылки.
chat-rail-shared = Отправлено здесь

chat-rail-merge-cli = Слить через GitHub CLI
chat-rail-merge-cli-confirm = Подтвердить #{ $number } через локальный gh
chat-rail-check-fix-short = Исправить
chat-rail-checks = Проверки
chat-rail-checks-still-running = Всё ещё выполняются
chat-rail-verdict-merged = Слито
chat-rail-verdict-closed = Закрыто
chat-rail-verdict-queued = В очереди слияния
chat-rail-verdict-fix = { $count ->
    [one] { $count } исправление
    [few] { $count } исправления
    [many] { $count } исправлений
   *[other] { $count } исправлений
}
chat-rail-verdict-running = Проверки выполняются
chat-rail-verdict-ready = Готово к слиянию
chat-rail-verdict-review = Ожидание ревью
chat-rail-verdict-conversations = { $count ->
    [one] { $count } открытое обсуждение
    [few] { $count } открытых обсуждения
    [many] { $count } открытых обсуждений
   *[other] { $count } открытых обсуждений
}
chat-rail-verdict-changes = Требуются изменения
chat-rail-verdict-passed = { $count ->
    [one] { $count } проверка пройдена
    [few] { $count } проверки пройдены
    [many] { $count } проверок пройдено
   *[other] { $count } проверок пройдено
}
chat-rail-verdict-approvals = { $count ->
    [one] { $count } одобрение
    [few] { $count } одобрения
    [many] { $count } одобрений
   *[other] { $count } одобрений
}
chat-rail-verdict-no-conflicts = Конфликтов нет
chat-rail-ready-start = Подготовить
chat-rail-ready-hint = Агент исправляет CI, замечания ревью и конфликты, коммитит и пушит, пока запрос не будет готов. Сам он ничего не сливает.
chat-rail-ready-running = Подготовка
chat-rail-ready-stop = Остановить
chat-rail-ready-score = ревью { $score }/{ $top }
chat-rail-ready-count = Готово: { $done } из { $total }
chat-rail-reviews = Ревью
chat-rail-review-unresolved = { $count } не решено
chat-rail-review-reviewing = Ревью…
chat-rail-review-waiting = Ожидание
chat-rail-review-again = Попросить { $name } о ещё одном ревью
chat-rail-review-asked = У { $name } запрошено ещё одно ревью
chat-rail-review-ask-failed = Не удалось запросить ревью: { $error }
chat-rail-tabs-add = Новая вкладка
chat-rail-tabs-new = Новая вкладка
chat-rail-tabs-blank = Попросить { $agent } заполнить эту вкладку
chat-rail-tabs-loading = Загрузка этой вкладки…
chat-rail-tabs-missing = Не удалось прочитать файл этой вкладки.
chat-rail-tabs-mode = { $agent } показывает здесь в вкладках то, что вы попросите
chat-rail-tabs-off = Выключить
chat-rail-tabs-close = Закрыть { $title }
chat-rail-tabs-closed = Закрыто: { $title }
chat-rail-tabs-undo = Отменить
chat-rail-tabs-recent = Недавно закрытые
chat-rail-tabs-reopen = Снова открыть { $title }
chat-rail-tabs-reopen-short = Открыть снова

chat-rail-in-review = Готов к ревью
chat-rail-to-draft = В черновик
chat-rail-to-review = Отметить готовым к ревью
chat-rail-draft-updating = Обновление…
