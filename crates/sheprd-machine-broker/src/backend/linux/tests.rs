#![allow(clippy::unwrap_used)]

use super::*;
use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixListener,
};

/// Both Firecracker and QEMU leave the same entry behind during shutdown.
/// Hold QEMU at its quit request so we can inspect the registry without
/// depending on a guest's actual shutdown time or access to KVM.
#[test]
fn shutdown_reserves_capacity_until_the_process_is_reaped() {
    let runtime = LinuxRuntime::new();
    let name = Name::try_from("guest".to_owned()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = args::RuntimePaths {
        dir: dir.path().into(),
        qmp_sock: dir.path().join("qmp.sock"),
        display_sock: dir.path().join("display.sock"),
        agent_sock: dir.path().join("agent.sock"),
        swtpm_sock: dir.path().join("swtpm.sock"),
    };
    let spec = args::LaunchSpec {
        qemu_binary: "/bin/sleep".into(),
        args: vec!["60".into()],
        needs_swtpm: false,
        swtpm_state_dir: dir.path().into(),
        agent_transport: AgentTransport::None,
        tcp_agent_guest_port: None,
    };
    let process = QemuProcess::spawn(&spec, None, &paths).unwrap();
    let listener = UnixListener::bind(&paths.qmp_sock).unwrap();
    let responder = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();
        socket.write_all(b"{\"QMP\":{}}\n").unwrap();
        assert!(lines.next().unwrap().unwrap().contains("qmp_capabilities"));
        socket.write_all(b"{\"return\":{}}\n").unwrap();
        assert!(lines.next().unwrap().unwrap().contains("quit"));
        socket
    });
    let boot = Arc::new(());
    let qmp = QmpClient::connect(paths.qmp_sock, |_| {}).unwrap();
    runtime.running.lock().unwrap().insert(
        name.to_string(),
        Running::Qemu(RunningQemu {
            boot: Arc::clone(&boot),
            offline: false,
            process,
            qmp,
            transport: ResolvedTransport::None,
        }),
    );
    assert!(runtime.transport(&name, false).is_ok());
    assert!(runtime.transport(&name, true).is_err());
    runtime
        .shutdown(&name, Shutdown::Qmp(Arc::new(())))
        .unwrap();
    assert_eq!(runtime.live_count(), 1);
    thread::scope(|scope| {
        let worker = scope.spawn(|| runtime.stop(&name, true));
        let mut socket = responder.join().unwrap();
        runtime.shutdown(&name, Shutdown::Qmp(boot)).unwrap();
        assert!(runtime.states()[name.as_str()].is_live());
        assert_eq!(runtime.live_count(), 1);
        assert!(matches!(runtime.stop(&name, true), Err(Error::Busy(_))));
        assert!(matches!(
            runtime.agent_request(&name, &AgentRequest::Hello),
            Err(Error::MachineNotRunning(_))
        ));
        socket.write_all(b"{\"return\":{}}\n").unwrap();
        assert_eq!(worker.join().unwrap().unwrap(), MachineState::Stopped);
    });
    assert_eq!(runtime.live_count(), 0);
}
