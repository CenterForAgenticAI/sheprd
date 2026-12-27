# Страница stacked pull request: чип, показывающий, какой это слой в стеке
# GitHub, и всплывающее окно, которое он открывает.

# $position считает слои снизу, начиная с 1; $size — сколько их всего.
pr-stack-chip = { $position }/{ $size }
pr-stack-chip-label = Слой { $position } из { $size } в стеке
pr-stack-popover = Стек
# $size — сколько слоёв в стеке; $base — ветка, в которую он вливается.
pr-stack-summary = Стек из { $size } поверх { $base } · снизу вверх
# Прочитано $count слоёв из $size в стеке.
pr-stack-truncated = Показаны первые { $count } из { $size } слоёв.
# $number — номер pull request.
pr-stack-open = Открыть #{ $number }

# Вердикт о слиянии на этом уровне; он также включает открытые слои ниже.
pr-stack-cant-merge = Пока нельзя слить
pr-stack-ready = { $count ->
    [one] Готов к слиянию { $count } pull request
    [few] Готово к слиянию { $count } pull request'а
   *[other] Готово к слиянию { $count } pull request'ов
}
pr-stack-ready-detail = { $count ->
    [1] Ниже больше нет открытых.
   *[other] Слияние также затронет открытые pull request'ы ниже, снизу вверх.
}
pr-stack-merged = Слито
pr-stack-merged-detail = Этот pull request и все ниже были слиты.
pr-stack-unread = Пока неизвестно
pr-stack-unread-detail = Не все pull request'ы ниже этого удалось прочитать, поэтому неизвестно, что именно попадёт при слиянии здесь. Проверьте стек на GitHub.

# Почему слой нельзя слить. $who — «#1362» или pr-stack-this.
pr-stack-this = Этот pull request
pr-stack-why-closed = { $who } закрыт.
pr-stack-why-draft = { $who } является черновиком.
pr-stack-why-conflicts = У { $who } есть конфликты слияния.
pr-stack-why-checks-failed = У { $who } есть неудачная проверка.
pr-stack-why-changes-requested = Для { $who } запрошены изменения.
pr-stack-why-checks-running = { $who } ожидает завершения проверок.
pr-stack-why-review-required = Для { $who } требуется ревью.
pr-stack-why-behind = { $who } отстаёт от базовой ветки.
pr-stack-why-held = { $who } удерживается защитой ветки.
pr-stack-why-undecided = { $who } всё ещё проверяется GitHub.

# Статус слоя под его номером, одним-двумя словами.
pr-stack-status-merged = Слит
pr-stack-status-ready = Готов
pr-stack-status-closed = Закрыт
pr-stack-status-draft = Черновик
pr-stack-status-conflicts = Конфликты
pr-stack-status-checks-failed = Проверки не прошли
pr-stack-status-changes-requested = Запрошены изменения
pr-stack-status-checks-running = Проверки выполняются
pr-stack-status-review-required = Нужно ревью
pr-stack-status-behind = Отстаёт
pr-stack-status-held = Заблокирован
pr-stack-status-undecided = Проверяется

# Запись pull request в очереди слияния его базовой ветки. $position считается с 1.
pr-stack-queue-chip = В очереди { $position }
pr-stack-queued = В очереди слияния, позиция { $position }
# $minutes — оценка GitHub, округлённая вверх.
pr-stack-queue-eta = Примерно { $minutes } мин до слияния
pr-stack-queue-queued = Ожидает своей очереди.
pr-stack-queue-awaiting-checks = Выполняются проверки его группы слияния.
pr-stack-queue-mergeable = Проверки прошли; он будет слит следующим.
pr-stack-queue-unmergeable = Его нельзя слить, и он покинет очередь.
pr-stack-queue-locked = Заблокирован, пока GitHub выполняет слияние.
pr-stack-queue-unknown = В очереди.

# Кнопки всплывающего окна. $count — сколько pull request'ов попадёт при слиянии.
pr-stack-merge = Слить стек ({ $count })
pr-stack-queue-add = Добавить стек в очередь
pr-stack-queue-remove = Убрать из очереди

# Подтверждение слияния стека или изменения очереди. $numbers перечисляет
# pull request'ы, например "#1361, #1362"; $head — начало увиденного head-коммита;
# $action — подпись кнопки способа слияния.
pr-stack-confirm-merge-title = { $count ->
    [one] Слить { $count } pull request?
    [few] Слить { $count } pull request'а?
   *[other] Слить { $count } pull request'ов?
}
pr-stack-confirm-merge-body = { $action } затронет { $numbers }, снизу вверх, на head-коммите { $head } для #{ $number }. GitHub отклонит действие, если ветка сдвинулась с тех пор.
pr-stack-confirm-merge = Слить стек
pr-stack-confirm-queue-title = Добавить #{ $number } в очередь слияния?
pr-stack-confirm-queue-body = Поставит в очередь { $numbers } на head-коммите { $head } для #{ $number }. Они будут слиты, когда проверки очереди пройдут.
pr-stack-confirm-queue = Добавить в очередь
pr-stack-confirm-dequeue-title = Убрать #{ $number } из очереди слияния?
pr-stack-confirm-dequeue-body = Запросы на слияние этого стека выше него тоже покинут очередь.
pr-stack-confirm-dequeue = Убрать
pr-stack-queue-add-one = Добавить в очередь слияния

# Стек, вычисленный по базовым веткам, а не поддерживаемый GitHub.
pr-stack-inferred = Вычислено по базовым веткам: каждый pull request сливается отдельно.
pr-stack-inferred-ready-detail = { $count ->
    [1] Ниже больше нет открытых.
   *[other] Сливайте их по одному, снизу вверх.
}

# Подтверждение очереди слияния во всплывающем окне Git. $numbers перечисляет
# pull request'ы, поставленные в очередь вместе, снизу вверх.
pr-stack-dialog-add-title = Добавить в очередь слияния
# $head — начало head-коммита, для которого был открыт диалог.
pr-stack-dialog-add-body = Поставит в очередь { $numbers } на head-коммите { $head }. Они будут слиты, когда проверки очереди пройдут.
pr-stack-dialog-add = Добавить в очередь
pr-stack-dialog-remove-title = Убрать из очереди слияния
pr-stack-dialog-remove-body = Запросы на слияние этого стека выше него тоже покинут очередь.
pr-stack-dialog-remove = Убрать
