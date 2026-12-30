# 텔레포트: 워크트리와 탭, 에이전트를 다른 호스트로 옮깁니다. 호스트, 저장소, 브랜치, 탭, 프로그램 이름과 대상이 실행하는 명령은 데이터입니다.
teleport-title = 텔레포트
teleport-subtitle = { $project } · { $host }의 { $worktree }
teleport-no-hosts = 저장한 다른 호스트가 없습니다. 기기에서 하나를 추가한 뒤 다시 시도하세요.
teleport-host-connected = 연결됨
teleport-host-ssh = 연결 안 됨. SSH로 닿음
teleport-checking = { $host }와(과) 실행 중인 프로그램을 확인하는 중…
teleport-to-origin = { $host } · { $repository }(으)로 옮깁니다. 같은 origin 원격입니다.
teleport-to-remote = { $host } · { $repository }(으)로 옮깁니다. 원격을 공유합니다.
teleport-to-name = { $host } · { $repository }(으)로 옮깁니다. 이름만 같고 원격은 다릅니다.
teleport-to-reclaim = { $host } · { $repository }(으)로 옮깁니다. 작업을 떠나온 체크아웃으로 되돌립니다.
teleport-to-existing = { $host } · { $path }(으)로 옮깁니다. 이미 있는 체크아웃을 엽니다.
teleport-to-clone = { $host } · { $path }(으)로 옮깁니다. 먼저 저장소를 그곳에 복제합니다.
teleport-to-copy = { $host } · { $path }(으)로 옮깁니다. 먼저 저장소를 그곳에 복사합니다.
teleport-state = 브랜치 { $branch } · { $unpushed ->
   *[other] 푸시 안 한 커밋 { $unpushed }개
} · { $changed ->
   *[other] 바뀐 파일 { $changed }개
}, 추적 안 함 { $untracked }개
teleport-github-token = { $host }은(는) 스스로 GitHub에 닿을 수 없습니다. 그래서 git pull과 push를 위해 GitHub CLI 토큰을 그곳의 이 저장소에 설치합니다.
teleport-github-unavailable = { $host }은(는) GitHub에 닿을 수 없고, 여기의 GitHub CLI도 로그인되어 있지 않습니다. 그래서 그곳에서 pull과 push가 동작하지 않습니다.
teleport-name-only = 이름으로만 맞췄습니다. 그곳의 이 저장소는 원격이 다릅니다.
teleport-tab = 탭 { $number }
teleport-tab-labeled = 탭 { $number }: { $label }
teleport-tab-herdr-2 = { $tab } · Herdr 2
teleport-tab-tmux = { $tab } · tmux
teleport-too-many-tabs = 모든 호스트에 열린 탭이 너무 많아 Herdr 2 탭 { $count }개를 더할 수 없습니다
teleport-too-many-tabs-host = { $host }에 열린 탭이 너무 많아 Herdr 2 탭 { $count }개를 더할 수 없습니다. 먼저 그 호스트의 탭을 닫으세요.
teleport-pane-shell = 셸
teleport-pane-resume = { $program }: 세션 이어 가기
teleport-pane-resume-chat = { $agent } 채팅: 기록과 함께 이어 가기
teleport-pane-new-chat = { $agent } 채팅: 새로 시작, 기록은 여기에 남음
teleport-pane-chat-arguments = { $chat } ({ $arguments })
teleport-pane-chat-tools = { $chat }, 추가 도구 제외: { $tools }
teleport-pane-handoff-again = { $program }: 인계 메모, 그다음 새로 시작
teleport-pane-handoff-to = { $program }: 인계 메모, { $agent }이(가) 이어 감
teleport-pane-start = { $command } 시작
teleport-pane-run = { $command } 실행
teleport-pane-missing = { $program }: 그곳에 설치 안 됨, 건너뜀
teleport-left-behind = 선택하지 않은 무시된 파일은 여기에 남습니다. 대상이 준비되면 여기의 프로그램은 종료되고 체크아웃은 남습니다.
teleport-moving-to = { $host }(으)로 옮기는 중…
teleport-step-starting = 시작하는 중
teleport-step-discover = 맞는 저장소를 찾는 중
teleport-step-review = 옮기기를 검토하는 중
teleport-step-clone = 저장소를 대상에 복사하는 중
teleport-step-open = 대상에서 저장소를 여는 중
teleport-step-handoff = 에이전트에게 인계 메모를 요청하는 중
teleport-step-capture = 커밋과 변경을 담는 중
teleport-step-transfer = 변경을 대상에 복사하는 중
teleport-step-fetch = 대상에서 브랜치를 가져오는 중
teleport-step-create-worktree = 대상 워크트리를 만드는 중
teleport-step-restore = 커밋 안 한 변경을 되살리는 중
teleport-step-tabs = 탭을 다시 만드는 중
teleport-step-retire = 원래 워크스페이스의 프로그램을 멈추는 중
teleport-step-credentials = 대상에 GitHub 자격 증명을 설치하는 중
teleport-step-sessions = 에이전트 세션을 옮기는 중
teleport-step-launch = 프로그램을 시작하는 중
teleport-keeps-moving = 이 대화상자를 닫아도 옮기기는 멈추지 않습니다.
teleport-source-closes-later = 원래 워크스페이스는 대상이 준비된 뒤에야 닫힙니다.
teleport-review = 검토
teleport-moving = 옮기는 중…
teleport-close = 닫기
teleport-hide = 숨기기
teleport-cancel = 취소
teleport-warning-started-afresh = { $program }을(를) 새로 시작했습니다: { $error }
teleport-warning-envrc = 저장소가 .envrc를 추적해서 GH_TOKEN을 넣지 않았습니다. git pull과 push는 그래도 동작합니다
teleport-warning-github = GitHub 접근을 설정하지 못했습니다: { $error }
teleport-warning-ignored-files = 무시된 파일을 복사하지 못했습니다: { $error }
teleport-warning-no-note-from = { $pane }에서 인계 메모가 없습니다: { $error }
teleport-warning-no-note = 인계 메모가 없습니다: { $error }
teleport-warning-missing = { $host }에 { $program }이(가) 설치되어 있지 않습니다
teleport-warning-pane-open = 원래 패인이 열린 채 남았습니다: { $error }
teleport-failed = 텔레포트 실패: { $error }
teleport-done = { $host }(으)로 텔레포트했습니다
teleport-done-warnings = { $count ->
   *[other] { $host }(으)로 텔레포트했습니다. 경고 { $count }개: { $first }
}

teleport-add-project = 프로젝트 추가 후 텔레포트
teleport-files-choose = 복사할 무시된 파일 선택…
teleport-files-retry = 무시된 파일 다시 검색
teleport-files-scanning = 무시된 파일을 찾는 중…
teleport-files-failed = 무시된 파일을 표시할 수 없습니다. 두 호스트에 Python 3이 필요합니다. 이 파일 없이 텔레포트할 수 있습니다. { $error }
teleport-files-empty = 복사 가능한 무시된 파일이 없습니다. 무시된 폴더와 1 MiB를 넘는 파일은 건너뜁니다.
teleport-files-summary = 무시된 파일 복사 · { $total }개 중 { $count }개 선택 · { $bytes } B
teleport-files-hint = 이 호스트에서 신뢰할 수 있는 비밀 정보만 선택하세요. 기존 파일은 덮어쓰지 않습니다. 무시된 폴더와 1 MiB를 넘는 파일은 건너뜁니다.
teleport-files-bytes = { $bytes } B
teleport-files-truncated = 복사 가능한 파일 중 처음 64개만 표시합니다.
teleport-files-limit = 8 MiB를 넘지 않도록 선택한 파일을 줄이세요.
teleport-choose-project = 일치하는 프로젝트가 여러 개입니다. 워크트리를 만들 위치를 선택하세요.
teleport-change-host = 호스트 변경

# Why a worktree an agent asked to move by itself stays where it is. $host is
# a device's name.
teleport-stay-off = 자동 이동이 꺼져 있습니다. 사용자가 설정 > 일반 > 자동 이동에서 켤 수 있습니다.
teleport-stay-not-answered = { $host }에 여유가 확실히 더 많지만, 워크트리가 그곳으로 자동 이동해도 되는지 사용자가 아직 답하지 않았습니다. 질문은 화면에 남아 있으며, 답변은 다음 이동부터 적용됩니다.
teleport-stay-history = 이전 자동 이동 기록을 읽거나 저장할 수 없어 아무것도 옮기지 않습니다. 사용자가 Sheprd의 상태 폴더에 쓸 수 있는지 확인할 수 있습니다. 그 안의 automatic-moves.json이 손상되었다면 Sheprd를 종료하고 이 파일을 삭제해 새 기록을 시작할 수 있지만, 지난 24시간 동안의 이동 제한도 함께 지워집니다.
teleport-stay-unnamed = 저장소, 브랜치 또는 기기의 이름이 없거나 너무 길어 Sheprd가 이 워크트리의 이동을 구분할 수 없습니다. 이동 제한을 지킬 수 없으므로 자동으로 옮기지 않습니다.
teleport-stay-cooldown = 조금 전에 이 워크트리의 자동 이동이 시작되었습니다(완료 여부와 무관). { $minutes }분 후에 다시 시작할 수 있습니다.
teleport-stay-daily-limit = 지난 24시간 동안 이 워크트리의 자동 이동이 완료되지 않은 것을 포함해 이미 { $moves }번 시작되었습니다.
teleport-stay-source-unknown = 이 기기의 부하를 아직 알 수 없습니다.
teleport-stay-source-not-busy = 이 기기는 바쁘지 않으므로 워크트리가 여기에 남습니다.
teleport-stay-no-allowed-host = 자동 이동에 쓸 수 있는 다른 기기 중 지금 이 워크트리를 받을 수 있는 것이 없습니다.
teleport-stay-target-unknown = 허용된 기기의 부하를 아직 알 수 없습니다.
teleport-stay-no-clear-gain = 이 기기보다 여유가 확실히 많은 허용된 기기가 없습니다.
teleport-stay-would-return = { $host }에 여유가 있지만, 지난 24시간 안에 그 기기로 또는 그 기기에서 이 워크트리의 자동 이동이 시작되었습니다(완료 여부와 무관).
teleport-stay-host-taken = { $host }에 여유가 있지만, 다른 워크트리의 자동 이동이 방금 그곳으로 시작되었습니다. 몇 분 후에 다시 시도하세요.

teleport-auto-queued = { $worktree }이(가) 자동으로 이동할 예정입니다
teleport-auto-queued-detail = 에이전트가 끝나기를 기다리는 중입니다. Sheprd를 종료하면 이동이 취소됩니다.
teleport-auto-checking = 여유가 있는 기기를 확인하는 중…
# 기기마다 한 번 묻습니다. 버튼은 취소, 허용 안 함, 허용입니다.
teleport-auto-ask = { $worktree }을(를) { $host }(으)로 자동 이동할까요?
teleport-auto-ask-detail = 에이전트가 이동을 요청했고, { $host }에 여유가 확실히 더 많습니다. 허용하면 Sheprd는 { $host }에 대해 다시 묻지 않으며, 모든 에이전트가 자신의 워크트리를 그곳으로 옮길 수 있습니다. .env 같은 작은 무시된 파일도 비밀번호와 키를 포함해 함께 복사됩니다.
# 이동이 더 기다리지 않게 된 후 설명 위에 표시됩니다.
teleport-auto-ask-late = 워크트리는 일단 그대로 남았습니다. 답변은 다음 이동부터 적용됩니다.
teleport-auto-allow = 허용
teleport-auto-refuse = 허용 안 함
# 에이전트가 대기 중인 이동에 대해 읽는 내용입니다.
teleport-auto-asking = 워크트리가 { $host }(으)로 자동 이동해도 되는지 사용자의 답변을 기다리는 중입니다.
teleport-auto-moving = { $worktree }을(를) { $host }(으)로 이동 중
teleport-auto-stopping = 이동을 중지하는 중…
teleport-auto-moved = { $worktree }이(가) 이제 { $host }에서 실행됩니다
teleport-auto-moved-detail = 빌드 캐시와 무시된 파일은 { $host }에 남아 있습니다.
# $count는 함께 옮겨진 .env 같은 작은 무시된 파일의 수, $host는 워크트리가 떠난 기기입니다.
teleport-auto-moved-files = { $count ->
   *[other] 작은 무시된 파일 { $count }개도 복사했습니다. 빌드 캐시와 다른 무시된 파일은 { $host }에 남아 있습니다.
}
teleport-auto-untold = 채팅에 이동 사실을 알리지 못했습니다. 채팅을 열어 에이전트에게 계속하라고 요청하세요.
teleport-auto-went-on = 이동하는 동안 { $host }의 채팅에서 작업이 계속되어 두 사본이 모두 열려 있습니다. 새 기기의 에이전트에게는 계속하라고 요청하지 않았습니다.
teleport-auto-unsure = Sheprd가 { $host }의 채팅에서 작업이 계속되었는지 확인하지 못해 두 사본이 모두 열려 있을 수 있습니다. 새 기기의 에이전트에게는 계속하라고 요청하지 않았습니다. 둘 다 확인한 후 한쪽에서 계속하세요.
teleport-auto-stayed = { $worktree }이(가) 이동하지 않았습니다
teleport-auto-dismiss = 닫기
teleport-auto-show = 보기
teleport-auto-busy = 자동 이동이 진행 중입니다. 끝난 후 다시 시도하세요.
teleport-auto-not-allowed = { $host }(으)로의 자동 이동은 허용되지 않습니다. 설정 > 일반 > 자동 이동에서 사용자가 허용할 수 있습니다.
teleport-auto-working = 이 워크트리의 에이전트가 아직 작업 중입니다. 모두 유휴 상태가 되면 이동하려면 --when-idle을 추가하세요.
teleport-auto-expired = 30분 안에 워크트리가 이동할 준비가 되지 않아 이동을 취소했습니다.
teleport-auto-chat-gone = 이동을 요청한 채팅이 더 이상 그곳에 열려 있지 않습니다.
teleport-auto-cancelled = 이동이 취소되었습니다.
teleport-auto-abandoned = 이동을 요청한 명령이 응답을 더 이상 기다리지 않아 워크트리가 그대로 남습니다.
teleport-auto-quit = 이동이 끝나기 전에 Sheprd가 종료되어 워크트리가 그대로 남습니다.
teleport-auto-failed = 이동하지 못했습니다.
teleport-auto-failed-step = 다음 단계에서 이동하지 못했습니다: { $step }
teleport-auto-copy-left = { $error } 사용되지 않는 새 워크트리가 { $host }에 남아 있을 수 있습니다.
teleport-auto-would-move = { $host }에 여유가 확실히 더 많아 워크트리가 그곳으로 이동합니다.
teleport-auto-would-move-idle = { $host }에 여유가 확실히 더 많아 에이전트가 유휴 상태가 되면 워크트리가 그곳으로 이동합니다.
teleport-auto-would-ask = { $host }에 여유가 확실히 더 많아 사용자가 허용하면 워크트리가 그곳으로 이동합니다. 이동을 요청하면 Sheprd가 사용자에게 묻습니다.
