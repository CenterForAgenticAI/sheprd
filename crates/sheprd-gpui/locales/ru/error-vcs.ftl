# Git в рабочих копиях, которые показывает приложение: коммиты, push,
# контрольные точки и индекс поиска по коду. Собственный вывод Git
# сохраняется как есть в $details.

error-vcs-cloud-host-unsupported = Для облачных машин это пока недоступно.
error-vcs-demo-host = Хосты демо-режима не запускают Git.

## Контрольные точки, хранящиеся как Git refs на каждом хосте.

error-vcs-checkpoint-branch = Эта контрольная точка была создана на другой ветке. Переключитесь на ту ветку, чтобы восстановить её.
error-vcs-checkpoint-busy = Выполняется merge, rebase, cherry-pick или revert. Сначала завершите или отмените его.
error-vcs-checkpoint-claimed = В этой рабочей копии уже выполняется другое изменение Git. Повторите попытку, когда оно завершится.
error-vcs-checkpoint-checkout = На хосте не найдена рабочая копия этой ветки.
error-vcs-checkpoint-missing = Эта контрольная точка больше не существует.
error-vcs-checkpoint-output = Не удалось разобрать вывод контрольной точки.
error-vcs-checkpoint-script = Команды Git для контрольной точки завершились с ошибкой
error-vcs-checkpoint-thread = Не удалось запустить рабочий процесс контрольных точек
error-vcs-checkpoint-unclaimable = На этом хосте нет ни Perl, ни flock, поэтому восстановление не может заблокировать другие изменения Git.
error-vcs-checkpoint-unborn = В этой рабочей копии ещё нет коммита, поэтому у неё нет контрольных точек.
error-vcs-checkpoint-worker = Рабочий процесс контрольных точек остановился.

## Поиск файлов и символов в рабочей копии.

error-vcs-code-index-cancelled = Чтение рабочей копии было отменено
error-vcs-code-index-root = Искать файлы и символы можно только в локальной рабочей копии Git

## Команды Git. "git commit" и "git push" — собственные команды Git.

error-vcs-git-busy = Операция Git уже выполняется.
error-vcs-git-commit-message = Введите сообщение коммита длиной не более 4096 символов.
# $kind — шаг, на котором произошла ошибка. $operation — его английское описание,
# показываемое для не перечисленных здесь шагов. $details — собственный вывод Git.
error-vcs-git-failed = { $kind ->
    [check-uncommitted] git check uncommitted files завершился с ошибкой: { $details }
    [check-unpushed] git check unpushed commits завершился с ошибкой: { $details }
    [commit] git commit завершился с ошибкой: { $details }
    [count-changes] git count changes завершился с ошибкой: { $details }
    [count-working-tree] git count working tree changes завершился с ошибкой: { $details }
    [fetch-pull-request] git fetch ветки pull request завершился с ошибкой: { $details }
    [fetch-stack-base] git fetch базы стека завершился с ошибкой: { $details }
    [find-branch-start] git поиск точки начала ветки завершился с ошибкой: { $details }
    [find-checkout] git поиск рабочей копии завершился с ошибкой: { $details }
    [forget-fetched-base] git забывание полученной базы завершился с ошибкой: { $details }
    [list-attribute-files] git list attribute files завершился с ошибкой: { $details }
    [list-branches] git list branches завершился с ошибкой: { $details }
    [list-files] git list files завершился с ошибкой: { $details }
    [list-merges] git список слияний ветки завершился с ошибкой: { $details }
    [list-untracked] git list untracked files завершился с ошибкой: { $details }
    [list-working-tree] git list working tree changes завершился с ошибкой: { $details }
    [prepare-remote-checkout] git подготовка удалённой рабочей копии pull request или issue завершился с ошибкой: { $details }
    [push] git push завершился с ошибкой: { $details }
    [read-attributes] git read attributes завершился с ошибкой: { $details }
    [read-branch-history] git чтение истории ветки завершился с ошибкой: { $details }
    [read-commit-subject] git чтение темы коммита завершился с ошибкой: { $details }
    [read-default-branch] git чтение ветки по умолчанию удалённого репозитория завершился с ошибкой: { $details }
    [read-stack-base] git чтение базы стека завершился с ошибкой: { $details }
    [read-head] git read HEAD завершился с ошибкой: { $details }
    [read-new-commit] git чтение нового коммита завершился с ошибкой: { $details }
    [read-working-tree-changes] git чтение изменений рабочего дерева завершился с ошибкой: { $details }
    [read-working-tree-state] git чтение состояния рабочего дерева завершился с ошибкой: { $details }
    [stage] git stage изменений завершился с ошибкой: { $details }
   *[other] git { $operation } завершился с ошибкой: { $details }
}
error-vcs-git-no-checkout = Локальная рабочая копия не выбрана.
error-vcs-git-nothing-to-commit = Нечего коммитить: в рабочей копии нет изменений.
error-vcs-git-not-checkout = Эта папка не находится в рабочей копии Git.
# $branch — имя ветки, на которой было указано рабочее пространство.
error-vcs-git-other-branch = Это рабочее пространство больше не находится на ветке { $branch }.
# $kind — шаг, на котором произошла ошибка. $operation — его английское описание,
# показываемое для не перечисленных здесь шагов.
error-vcs-git-process = { $kind ->
    [start-worker] Не удалось запустить рабочий процесс Git.
   *[other] Не удалось выполнить: { $operation }.
}
error-vcs-git-pull-request-base = Эта ветка является веткой по умолчанию репозитория; из неё нельзя открыть pull request.
error-vcs-git-pull-request-title = У ветки нет коммита для описания. Сделайте коммит перед открытием pull request.
error-vcs-git-worker = Рабочий процесс Git остановился. Повторите операцию.
error-vcs-git-restack-dirty = Зафиксируйте или спрячьте изменения рабочей копии перед перераскладкой стека.
error-vcs-git-restack-merges = Среди собственных коммитов ветки есть слияние, которое rebase отбросит; перераскладьте её вручную.
error-vcs-git-restack-moved = Рабочая копия перешла на другую ветку или коммит; снова запустите перераскладку из её ветки.
# $details — собственный вывод Git.
error-vcs-git-restack-stopped = Rebase остановился: { $details }. Разрешите конфликты и выполните `git rebase --continue` или `git rebase --abort`, чтобы отменить его.
error-vcs-git-restack-target = Нельзя выполнить rebase на базу стека или коммит слитого слоя.

error-vcs-checkpoint-rewind = Нельзя безопасно откатить. Проверьте связанные контрольные точки, HEAD, индекс и рабочие файлы.
