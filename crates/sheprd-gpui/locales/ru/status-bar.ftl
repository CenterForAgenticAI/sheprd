# Строка состояния вдоль нижней границы окна.

status-bar-label = Строка состояния
# Подключение к демону Herdr, пока оно не просто установлено. «Сервер Herdr» — демон.
status-bar-connecting = Подключение…
status-bar-starting-daemon = Запуск сервера Herdr…
status-bar-awaiting-snapshot = Подключено; ожидание снимка
status-bar-connected = Подключено
status-bar-disconnected = Отключено
status-bar-detached = Отсоединено (демон продолжает работу)
# $status — одно из состояний выше, $error — причина сбоя.
status-bar-status-error = { $status }: { $error }
# Операция со вкладкой, временно занимающая единственный слот запуска вкладки демона.
status-bar-checking-worktree-setup = Проверка настройки рабочего дерева…
status-bar-preparing-worktree-script = Подготовка скрипта рабочего дерева…
status-bar-worktree-script-approval = Ожидание одобрения скрипта рабочего дерева…
status-bar-opening-worktree-script = Открытие вкладки скрипта рабочего дерева…
status-bar-opening-chat-tab = Открытие вкладки чата…
status-bar-reopening-agent-tab = Повторное открытие вкладки агента…
status-bar-preparing-cloud-setup = Подготовка облачной настройки…
# Хост с аутентификацией через Tailscale SSH ждёт подтверждения в браузере.
status-bar-tailscale = Tailscale SSH: подтвердите личность
# Режим изменения размера панели; клавиши оставьте как есть.
status-bar-resize = Размер
status-bar-resize-keys = h j k l или стрелки — размер, Esc — выход
status-bar-theme = Тема
status-bar-shortcuts = Сочетания
status-bar-report-issue = Сообщить о проблеме
# Кнопка для элементов, не поместившихся в строку состояния, и её название для скринридера.
status-bar-overflow = +{ $count }
status-bar-overflow-label = { $count ->
    [one] Ещё { $count } элемент строки состояния
    [few] Ещё { $count } элемента строки состояния
   *[other] Ещё { $count } элементов строки состояния
}
status-bar-lens-agents = Агенты
status-bar-lens-system = Система
status-bar-lens-network = Сеть
status-bar-lens-tools = Инструменты
status-bar-update-available = Доступно обновление
# Название кнопки версии для скринридера; $version — версия приложения.
status-bar-version = Версия { $version }
# Модель сфокусированного агента; $model — её собственное имя.
status-bar-model = Модель { $model }
status-bar-change-model = Сменить модель
# Значок кофеина: название и подсказка при включении/выключении.
status-bar-awake-display = Не гасить экран
status-bar-awake-system = Не усыплять систему
status-bar-awake-until-agents = пока агенты не закончат
status-bar-awake-display-until-agents = Экран не гаснет, пока агенты не закончат
status-bar-awake-system-until-agents = Система не засыпает, пока агенты не закончат
status-bar-awake-display-on = Экран не гаснет · ПКМ: пока агенты не закончат
status-bar-awake-system-on = Система не засыпает · ПКМ: пока агенты не закончат
status-bar-awake-display-off = Не гасить экран · ПКМ: пока агенты не закончат
status-bar-awake-system-off = Не усыплять систему · ПКМ: пока агенты не закончат

# Элемент «Устройства»: сколько других устройств подключено и список остальных.
status-bar-hosts-summary = Подключено устройств: { $online } из { $total }
status-bar-hosts-all-connected = Все устройства подключены.
status-bar-hosts-overview = Обзор устройств
# Приостановленное устройство в списке: клик возобновляет его.
status-bar-hosts-resume = На паузе · нажмите для возобновления

status-bar-hosts-network = Сеть хостов
