# `sheprd mcp`: аргументы инструмента отклонены или сервер не смог обслужить запрос.

# $name — имя аргумента; $choices — значения, которые он принимает, через запятую.
error-mcp-choice = { $name } должен быть одним из: { $choices }
error-mcp-executable = Не удалось определить, где находится этот исполняемый файл sheprd
error-mcp-missing = { $name } обязателен
error-mcp-off = Сервер MCP выключен; включите его в Настройки Sheprd > Основные
error-mcp-range = { $name } должен быть от { $min } до { $max }
# $error — собственный текст сервера.
error-mcp-serve = Не удалось обслужить MCP: { $error }
error-mcp-serve-only = `sheprd mcp` обслуживает только когда его запускает MCP-клиент
error-mcp-too-long = { $name } должен быть не длиннее { $max } байт
# $expected — какое значение ожидается, например «строка».
error-mcp-type = { $name } должен быть { $expected }
error-mcp-unknown = Этот инструмент не принимает аргумент с именем { $name }

error-mcp-decode = Не удалось прочитать снимок экрана машины: { $error }
error-mcp-machines-off = Инструменты виртуальных машин MCP выключены; включите их в Sheprd в «Настройки > Общие»
error-mcp-picture = Не удалось сохранить снимок экрана машины: { $error }
error-mcp-picture-too-large = Экран машины не помещается в одно сообщение MCP, даже в самом маленьком размере
