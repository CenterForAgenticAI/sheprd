# Вкладки источника в диалоге нового рабочего дерева (новая ветка, рабочая копия
# не открытая в Herdr, локальная ветка, pull request, issue) и выбор уже
# существующего рабочего дерева.

# Как экранный диктор называет ряд вкладок.
worktree-source-tabs = Источник рабочего дерева
# Вкладки, короткие и строчные: они стоят рядом в одной строке.
worktree-source-tab-new = новое
worktree-source-tab-existing = существующее
worktree-source-tab-branch = ветка
worktree-source-tab-pull-requests = PR
worktree-source-tab-issues = задачи
# Имя вкладки с числом строк, подходящих под поиск, для экранных дикторов.
worktree-source-tab-hits = { $tab } { $hits }
worktree-source-sign-in-pull-requests = Войдите в GitHub в Sheprd (кнопка аккаунта справа сверху), чтобы показать pull request'ы.
worktree-source-sign-in-issues = Войдите в GitHub в Sheprd (кнопка аккаунта справа сверху), чтобы показать задачи.
# Вкладка pull request проекта GitLab, которая показывает только его задачи.
worktree-source-gitlab-merge-requests = Merge request'ы GitLab здесь пока не показываются; вкладка задач показывает задачи проекта.

worktree-source-search = Поиск рабочих копий, веток, pull request'ов, задач...
# Поле имени новой рабочей копии, пустое, пока пользователь не введёт его.
worktree-source-default-name = Имя по умолчанию
worktree-source-name = Имя

# Сколько строк показывает поиск из общего числа.
worktree-source-count-existing = { $total ->
        [one] { $shown } из { $total } рабочей копии, не открытой в Sheprd
        [few] { $shown } из { $total } рабочих копий, не открытых в Sheprd
       *[other] { $shown } из { $total } рабочих копий, не открытых в Sheprd
    }
worktree-source-count-branches = { $total ->
        [one] { $shown } из { $total } локальной ветки без рабочей копии
        [few] { $shown } из { $total } локальных веток без рабочей копии
       *[other] { $shown } из { $total } локальных веток без рабочей копии
    }
worktree-source-count-pull-requests = { $total ->
        [one] { $shown } из { $total } открытого pull request
        [few] { $shown } из { $total } открытых pull request'ов
       *[other] { $shown } из { $total } открытых pull request'ов
    }
worktree-source-count-issues = { $total ->
        [one] { $shown } из { $total } открытой задачи
        [few] { $shown } из { $total } открытых задач
       *[other] { $shown } из { $total } открытых задач
    }
worktree-source-no-matching-checkouts = Подходящих рабочих копий нет.
worktree-source-all-checkouts-open = Все рабочие копии этого репозитория уже открыты.
worktree-source-no-matching-branches = Подходящих веток нет.
worktree-source-all-branches-checked-out = У каждой ветки уже есть рабочая копия.
worktree-source-no-pull-requests = Подходящих открытых pull request'ов нет.
worktree-source-no-issues = Подходящих открытых задач нет.
worktree-source-loading = Загрузка...
# $name — путь рабочей копии, ветка, pull request или задача.
worktree-source-opening = Открытие { $name }. Закрытие окна не отменит действие.
worktree-source-creating = Создание рабочей копии для { $name }. Закрытие окна не отменит действие.
worktree-source-existing-note = При открытии рабочая копия добавляется в Sheprd; ничего не создаётся.
worktree-source-branch-note = Рабочая копия использует локальную ветку как есть.
# Метки рядом с заголовком строки.
worktree-source-detached = без ветки
worktree-source-draft = черновик
# Pull request, чья head-ветка находится в форке.
worktree-source-from-fork = из форка

worktree-source-already-exists = Рабочее дерево уже существует
worktree-source-reused = Удалённая ветка существующего рабочего дерева обновлена.
worktree-source-pull-failed = Не удалось обновить удалённую ветку существующего рабочего дерева: { $error }
# Обновление завершилось после того, как пользователь выбрал другой хост. $result — его результат.
worktree-source-background-result = { $host }: { $result }
worktree-source-no-checkout-path = Демон не сообщил путь новой рабочей копии, поэтому заметка контекста агента не была записана.

# Выбор существующего рабочего дерева.
worktree-source-search-worktrees = Поиск рабочих деревьев...
worktree-source-count-worktrees = { $total ->
        [one] { $shown } из { $total } рабочего дерева
        [few] { $shown } из { $total } рабочих деревьев
       *[other] { $shown } из { $total } рабочих деревьев
    }
# Рядом с рабочей копией, которую уже открыло рабочее пространство Herdr.
worktree-source-open = открыто
worktree-source-loading-worktrees = Загрузка рабочих деревьев...
worktree-source-no-matching-worktrees = Подходящих рабочих деревьев нет. Попробуйте более короткий запрос.
worktree-source-worktrees-unavailable = Рабочие деревья недоступны.
worktree-source-no-worktrees = Для этого репозитория не найдено рабочих деревьев Git.
