# Всплывающее окно Git в заголовке окна для выбранной рабочей копии и её
# pull request.

git-menu-checking = Проверка рабочего дерева...
git-menu-clean = Нет незафиксированных изменений
# Добавленные и удалённые строки, как "+12 -3", и неотслеживаемые файлы/папки.
git-menu-changes = { $untracked ->
        [0] +{ $additions } -{ $deletions }
        [one] +{ $additions } -{ $deletions }, { $untracked } неотслеживаемый элемент
       *[other] +{ $additions } -{ $deletions }, неотслеживаемых элементов: { $untracked }
    }
git-menu-commit = Коммит...
git-menu-push = Отправить
git-menu-open-pull-request = Открыть pull request #{ $number }
git-menu-create-pull-request = Создать pull request
git-menu-checks-and-comments = Проверки и комментарии
git-menu-comment = Комментарий...
git-menu-merge = Слить...
git-menu-not-committed = { $untracked ->
        [0] Ещё не закоммичено
       *[other] Ещё не закоммичено (неотслеживаемых: { $untracked })
    }
git-menu-draft = Черновик — не готово к ревью
git-menu-ready = Готово к ревью
# Заголовки рядом с состоянием ревью, готовностью к слиянию и проверками.
git-menu-review-heading = Ревью
git-menu-merge-heading = Слияние
git-menu-checks-heading = Проверки
git-menu-loading-pull-request = Загрузка pull request...
git-menu-open-in-browser = Открыть в браузере
# Перекладка ветки после слияния pull request ниже в стеке GitHub.
# $base — базовая ветка стека; $number — слитый pull request;
# $branch — выбранная ветка.
git-menu-restack = Переложить на { $base }...
git-menu-restack-title = Переложить на { $base }
git-menu-restack-body = #{ $number } был слит ниже этой ветки, но она всё ещё несёт свои старые коммиты. Перекладка перенесёт только собственные коммиты { $branch } на { $base } в актуальном состоянии на remote. Она меняет только эту рабочую копию и ничего не отправляет; если коммиты конфликтуют, rebase остановится для разрешения конфликтов.
git-menu-restack-confirm = Переложить
# Что показывает выполняемое действие Git.
git-menu-running-commit = Создание коммита...
git-menu-running-push = Отправка...
git-menu-running-pull-request = Создание pull request...
git-menu-running-restack = Перекладка...
# Результат перекладки. $remote и $base указывают, куда она теперь опирается.
git-menu-restacked = Ветка { $branch } переложена на { $remote }/{ $base }; отправьте её с --force-with-lease, когда будете готовы.
git-menu-restack-unchanged = Нечего перекладывать: { $branch } больше не несёт слитые коммиты.
git-menu-restack-changed = Ветка или её стек изменились с момента открытия этого диалога. Проверьте ещё раз.
