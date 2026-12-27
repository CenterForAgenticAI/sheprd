# Сбои создания нового рабочего дерева для работы над herdr-core (Herdr 2),
# который не хранит собственных рабочих деревьев, поэтому чекаут делается
# там, где сделал бы Herdr 1. $complaint — собственное сообщение Git,
# его словами.

error-client-worktree-fetch = Git не смог получить данные: { $complaint }
error-client-worktree-gave-up = Новое рабочее дерево оставлено: его запуск остановился или истекло время
error-client-worktree-no-home = На этом компьютере нет домашней папки для новых рабочих деревьев
error-client-worktree-no-repository-name = У репозитория этой папки нет имени для файла рабочего дерева
error-client-worktree-refused = Git отклонил новое рабочее дерево: { $complaint }
error-client-worktree-start = Git не удалось запустить
