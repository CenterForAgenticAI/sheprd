# Раздел «Безопасность»: приватные отчёты об уязвимостях в triage и оповещения
# Dependabot по репозиториям окна, а также страница отдельного элемента.
# Имена репозиториев, пакетов, advisory и авторов отчётов, а также то, что пишет
# GitHub, показываются как есть.

security-title = Безопасность
security-subtitle = Приватные отчёты и оповещения Dependabot
security-refresh = Обновить
security-updating = Обновление…
# Когда последнее чтение завершилось: $ago — как давно, например 5 мин назад.
security-updated = Обновлено { $ago }
security-no-workspace = Сначала откройте рабочее пространство

security-reading-repositories = Чтение репозиториев…
security-sign-in = Войдите в GitHub в Sheprd (кнопка аккаунта справа вверху), чтобы читать оповещения безопасности и отчёты.
security-no-repository = В рабочих пространствах этого окна не открыт ни один репозиторий github.com.
security-no-match = Ничего не подходит под поиск и выбранные фильтры.
# $repositories — список имён репозиториев.
security-quiet = Нет открытых оповещений, видимых этому аккаунту: { $repositories }
security-alerts-off = Оповещения Dependabot выключены: { $repositories }
security-alerts-unreadable = Оповещения Dependabot недоступны для чтения с этим входом GitHub: { $repositories }
security-reports-unreadable = Приватные отчёты об уязвимостях недоступны для чтения с этим входом GitHub: { $repositories }
# Репозиторий, на который GitHub не ответил.
security-repository-failed = { $repository }: { $error }
security-reports-failed = приватные отчёты: { $error }

security-reported = Сообщено вам
# $more — "yes", когда у GitHub есть больше элементов, чем прочитано на странице.
security-reported-count = { $more ->
        [yes] { $count }+ приватных отчётов об уязвимостях в triage
       *[no] { $count ->
            [one] { $count } приватный отчёт об уязвимости в triage
            [few] { $count } приватных отчёта об уязвимостях в triage
            [many] { $count } приватных отчётов об уязвимостях в triage
           *[other] { $count } приватных отчётов об уязвимостях в triage
        }
    }
security-in-triage = { $count } в triage
security-reported-by = сообщил(а) { $login }
security-open-count = { $count } открыто
security-open-of = { $shown } из { $total } открытых
# Заголовок карточки репозитория: его хост, затем сколько оповещений открыто.
security-repository-detail = { $host } · { $count }
security-fixed-in = исправлено в { $version }
security-no-fix = исправленной версии пока нет
security-dependabot = Dependabot
security-start-agent = Запустить агента
security-filter = Фильтр: сводка, пакет, advisory, репозиторий, автор…

security-severity = { $severity ->
        [critical] Критическая
        [high] Высокая
        [moderate] Средняя
       *[low] Низкая
    }
security-unrated = Без оценки
security-severity-cvss = { $severity ->
        [critical] Критическая
        [high] Высокая
        [moderate] Средняя
       *[low] Низкая
    } · CVSS { $score }
security-reporter-rating = { $severity ->
        [critical] Критическая
        [high] Высокая
        [moderate] Средняя
       *[low] Низкая
    } · оценка автора

# Страница элемента.
security-private-reports = Приватные отчёты
security-show-list = Показать список
security-hide-list = Скрыть список
# Какой элемент списка показан.
security-position = { $at } из { $count }
security-previous = Назад
security-next = Далее
security-open-on-github = Открыть на GitHub
security-close = Закрыть
security-tag-open = Открыто
security-tag-triage = Разбор
security-tab-overview = Обзор
security-tab-advisory = Рекомендация
security-tab-dependency = Путь зависимости
security-tab-report = Отчёт
security-tab-draft = Черновик advisory
security-tab-conversation = Обсуждение
security-not-read = Не прочитано из GitHub.
security-reading = Чтение из GitHub…
security-page-failed = GitHub не отдал эту страницу: { $error }
security-try-again = Попробовать снова
security-no-description = Описания нет.
# $date — дата вроде Oct 14, 2026, $ago — как давно это было.
security-date = { $month ->
        [1] янв.
        [2] февр.
        [3] марта
        [4] апр.
        [5] мая
        [6] июня
        [7] июля
        [8] авг.
        [9] сент.
        [10] окт.
        [11] нояб.
       *[12] дек.
    } { $day }, { $year } · { $ago }

# Страница оповещения.
security-what-happened = Что произошло
security-upgrade-to-fix = Обновить для исправления
security-no-fixed-version = Исправленной версии пока нет
security-copied = Команда скопирована
security-pulls-in = { $manifest } подтягивает затронутую версию.
security-no-fix-known = GitHub не знает исправленной версии: удалите зависимость или снизьте риск.
security-fix-with-agent = Исправить с агентом
# $file — имя файла манифеста, например Cargo.lock.
security-open-file = Открыть { $file }
security-dismiss = Отклонить на GitHub
security-direct = Прямая: она указана в манифесте
security-transitive = Транзитивная: её подтягивает другая зависимость
security-runtime = Runtime: поставляется вместе с проектом
security-development = Разработка: нужна только для сборки или тестов
security-unknown = GitHub не смог определить
security-dependabot-fix = Исправление Dependabot
security-lockfile-note = GitHub не говорит, какая зависимость её подтягивает; это видно в lockfile.
security-open-lockfile = Открыть lockfile
security-references = Ссылки
security-fact-package = Пакет
security-fact-relationship = Связь
security-fact-scope = Область
security-fact-manifest = Манифест
security-fact-requirement = Требование
security-fact-affected-versions = Затронутые версии
security-fact-severity = Серьёзность
security-fact-installed = Установлено
security-fact-identifiers = Идентификаторы
security-fact-weakness = Слабое место
security-fact-opened = Открыто
security-fact-score = Оценка
security-fact-vector = Вектор
security-fact-published = Опубликовано
security-fact-rating = Оценка
security-fact-affected = Затронуто
security-fact-draft = Черновик advisory
security-fact-reporter = Автор отчёта
security-fact-filed = Отправлено
security-fact-credit = Благодарность

# Страница отчёта.
security-report = Отчёт
security-investigate = Исследовать с агентом
security-triage = Принять или закрыть на GitHub
security-private = Приватно до публикации
security-private-note = Его видят только мейнтейнеры репозитория и автор отчёта. Принятие откроет черновик advisory; ветка обсуждения автора останется на GitHub.
# Пакет в черновике: $package, его экосистема, затронутые версии и то,
# опубликована ли исправленная версия.
security-draft-package = { $package } ({ $ecosystem }) { $vulnerable } · { $fixed ->
        [yes] исправлено в { $patched }
       *[no] исправленной версии пока нет
    }
security-draft-empty = В черновике пока нет пакетов, оценки или благодарностей.
security-no-comments = Комментариев пока нет.
security-reply = Ответить на GitHub
security-read-on-github = Читать на GitHub
security-comments-unavailable = GitHub не смог перечислить комментарии к этому отчёту: его API комментариев — preview для публичных репозиториев.
security-comments-more = Показаны только первые { $count } комментариев.

# Запуск агента для элемента.
security-no-host = Покажите хост с рабочим пространством в { $repository }, чтобы запускать там агентов
security-menu-closed = Меню рабочего пространства не открылось
security-agents-need-git = Агентам нужно рабочее пространство Git на этой машине или SSH-хосте
security-clear-search = Очистить поиск
