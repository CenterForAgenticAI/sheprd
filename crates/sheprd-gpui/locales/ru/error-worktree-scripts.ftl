# Почему не удалось прочитать или запустить скрипт worktree.
# .herdr/worktree.toml — файл, из которого читаются скрипты.

error-worktree-scripts-busy = Другой скрипт рабочего дерева ещё запускается
error-worktree-scripts-checkout = Демон не определил рабочую копию этого пространства
error-worktree-scripts-copy = Не удалось скопировать файлы, перечисленные в .worktreeinclude: { $error }
error-worktree-scripts-copy-unsupported = .worktreeinclude пока не поддерживается в Windows; его файлы не были скопированы
error-worktree-scripts-encoding = .herdr/worktree.toml имеет некорректную кодировку UTF-8
error-worktree-scripts-not-git = Это пространство не является Git-рабочей копией, известной Herdr
error-worktree-scripts-nul = Скрипты в .herdr/worktree.toml не должны содержать байты NUL
# $error — сообщение парсера TOML.
error-worktree-scripts-parse = .herdr/worktree.toml: { $error }
error-worktree-scripts-read = Не удалось прочитать .herdr/worktree.toml: { $error }
error-worktree-scripts-remote = Не удалось прочитать .herdr/worktree.toml на хосте: { $error }
error-worktree-scripts-response = Неожиданный ответ демона при открытии вкладки скрипта
error-worktree-scripts-setup-expired = Ожидающая настройка истекла; запустите скрипт настройки из меню рабочего дерева
# $limit — число байт.
error-worktree-scripts-size = .herdr/worktree.toml превышает { $limit } байт
error-worktree-scripts-unsupported-host = Скрипты рабочего дерева пока нельзя читать из дистрибутива WSL
