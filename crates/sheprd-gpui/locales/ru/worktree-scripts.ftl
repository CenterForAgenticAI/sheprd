# Скрипты рабочего дерева репозитория (.herdr/worktree.toml): setup при
# создании рабочего дерева, run из меню рабочего пространства и archive перед
# удалением рабочей копии. $kind — setup, run или archive; $path — файл.

worktree-scripts-none =
    { $kind ->
        [setup] В { $path } нет скрипта setup
        [run] В { $path } нет скрипта run
       *[archive] В { $path } нет скрипта archive
    }
# $error объясняет причину.
worktree-scripts-not-started =
    { $kind ->
        [setup] Не удалось запустить скрипт setup: { $error }
        [run] Не удалось запустить скрипт run: { $error }
       *[archive] Не удалось запустить скрипт archive: { $error }
    }
worktree-scripts-remove-failed = Удаление рабочего дерева: { $error }
# Скрипт archive рабочего пространства Herdr 2 завершился с ошибкой в своей вкладке, где видна причина.
worktree-scripts-archive-failed = Скрипт archive завершился с ошибкой, поэтому рабочее дерево сохранено. Причина показана в его вкладке.

# Страница с запросом перед запуском скрипта.
worktree-scripts-ask-setup = Запустить скрипт setup этого рабочего дерева?
worktree-scripts-ask-run = Запустить скрипт run этого рабочего дерева?
worktree-scripts-ask-archive = Запустить скрипт archive перед удалением?
# $repo — имя репозитория; $tab — имя новой вкладки, как его называет ключ скрипта в файле.
worktree-scripts-asks = { $repo } запрашивает запуск этого из { $path } в новой вкладке «{ $tab }» его рабочей копии:
worktree-scripts-others = Доверие этому файлу также означает доверие его другим скриптам:
# $host — устройство, на котором работает демон.
worktree-scripts-trust-note = Скрипты выполняются через sh на { $host }, хосте демона. Доверие запоминается для { $repo } там до изменения файла.
worktree-scripts-trust-run = Доверять и запустить
worktree-scripts-skip = Не запускать
worktree-scripts-skip-archive = Удалить без запуска
