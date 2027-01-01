//! All database tests run against an explicit test database or an isolated local cluster.
//! Each pool retains its lease until the test finishes. The last lease stops the cluster.

#[cfg(unix)]
mod local {
    use std::{
        env, fs, io,
        net::TcpListener,
        os::unix::fs::DirBuilderExt,
        path::PathBuf,
        process::{Command, Stdio},
        sync::{Arc, Mutex, Weak},
    };

    static ACTIVE: Mutex<Weak<Cluster>> = Mutex::new(Weak::new());

    pub(super) struct Cluster {
        dir: PathBuf,
        bin: PathBuf,
        url: String,
    }

    fn checked(command: &mut Command) -> io::Result<()> {
        if command.stdout(Stdio::null()).status()?.success() {
            Ok(())
        } else {
            Err(io::Error::other("PostgreSQL test command failed"))
        }
    }

    fn bin_dir() -> PathBuf {
        if Command::new("initdb")
            .arg("--version")
            .output()
            .is_ok_and(|s| s.status.success())
        {
            return PathBuf::new();
        }
        let path = Command::new("pg_config").arg("--bindir").output().expect(
            "install PostgreSQL server tools or set DATABASE_URL for an isolated test database",
        );
        assert!(path.status.success(), "pg_config --bindir failed");
        PathBuf::from(String::from_utf8(path.stdout).unwrap().trim())
    }

    fn nonce() -> String {
        let bytes = crate::session::random::<16>().unwrap();
        format!("{:032x}", u128::from_be_bytes(bytes))
    }

    impl Cluster {
        fn control(&self) -> Command {
            let mut command = Command::new(self.bin.join("pg_ctl"));
            command
                .arg("-D")
                .arg(self.dir.join("data"))
                .args(["-w", "-t", "45"]);
            command
        }

        fn client(&self, tool: &str) -> Command {
            let (password, address) = self
                .url
                .strip_prefix("postgres://postgres:")
                .unwrap()
                .split_once("@127.0.0.1:")
                .unwrap();
            let mut command = Command::new(self.bin.join(tool));
            command
                .env("PGHOST", "127.0.0.1")
                .env("PGPORT", address.strip_suffix("/postgres").unwrap())
                .env("PGUSER", "postgres")
                .env("PGPASSWORD", password)
                .args(["-w", "-d", "postgres"]);
            command
        }

        pub(super) fn restore(&self, schema: &str) -> super::Database {
            let copy = Arc::new(Self::start().unwrap());
            let backup = copy.dir.join("drill.dump");
            checked(
                self.client("pg_dump")
                    .args(["-Fc", "-n", schema, "-f"])
                    .arg(&backup),
            )
            .unwrap();
            checked(
                copy.client("pg_restore")
                    .args(["--single-transaction", "--no-owner", "--no-privileges"])
                    .arg(&backup),
            )
            .unwrap();
            super::Database {
                url: copy.url.clone(),
                lease: Some(copy),
            }
        }

        fn start() -> io::Result<Self> {
            let bin = bin_dir();
            let dir = env::temp_dir().join(format!("burncloud-pg-{}", nonce()));
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
            let mut cluster = Self {
                dir,
                bin,
                url: String::new(),
            };
            let password = nonce();
            let file = cluster.dir.join("password");
            fs::write(&file, &password)?;
            checked(
                Command::new(cluster.bin.join("initdb"))
                    .arg("-D")
                    .arg(cluster.dir.join("data"))
                    .args([
                        "--no-sync",
                        "--locale=C",
                        "--encoding=UTF8",
                        "--auth=scram-sha-256",
                        "--username=postgres",
                        "--pwfile",
                    ])
                    .arg(&file),
            )?;
            fs::remove_file(&file)?;
            let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
            let options=format!("-h 127.0.0.1 -p {port} -c unix_socket_directories='' -c jit=off -c timezone=UTC -c log_min_error_statement=panic");
            checked(
                cluster
                    .control()
                    .arg("-l")
                    .arg(cluster.dir.join("server.log"))
                    .arg("-o")
                    .arg(options)
                    .arg("start"),
            )?;
            cluster.url = format!("postgres://postgres:{password}@127.0.0.1:{port}/postgres");
            Ok(cluster)
        }
    }

    impl Drop for Cluster {
        fn drop(&mut self) {
            if self.dir.join("data/postmaster.pid").exists()
                && checked(self.control().args(["-m", "fast", "stop"])).is_err()
            {
                eprintln!("PostgreSQL did not stop, retaining {}", self.dir.display());
                return;
            }
            if let Err(error) = fs::remove_dir_all(&self.dir) {
                eprintln!("Could not remove PostgreSQL fixture: {error}");
            }
        }
    }

    pub(super) fn acquire() -> super::Database {
        let mut active = ACTIVE.lock().unwrap();
        let cluster = active.upgrade().unwrap_or_else(|| {
            let cluster = Arc::new(Cluster::start().expect("isolated PostgreSQL startup"));
            *active = Arc::downgrade(&cluster);
            cluster
        });
        super::Database {
            url: cluster.url.clone(),
            lease: Some(cluster),
        }
    }
}

pub(crate) struct Database {
    pub(crate) url: String,
    #[cfg(unix)]
    lease: Option<std::sync::Arc<local::Cluster>>,
}

#[cfg(unix)]
pub(crate) fn restore(db: &Database, schema: &str) -> Option<Database> {
    db.lease.as_ref().map(|cluster| cluster.restore(schema))
}

pub(crate) fn acquire() -> Database {
    if let Ok(url) = std::env::var("DATABASE_URL") {
        assert!(
            !url.is_empty(),
            "DATABASE_URL must identify an isolated database"
        );
        return Database {
            url,
            #[cfg(unix)]
            lease: None,
        };
    }
    #[cfg(unix)]
    {
        local::acquire()
    }
    #[cfg(not(unix))]
    panic!("set DATABASE_URL for an isolated test database")
}

pub(crate) const TRACE_FIXTURE: &str = r#"
            CREATE TABLE holds(account text,request text,state text,amount bigint,hold_key text);
            CREATE TABLE entries(id int,account_id text,reference text,entry_key text,
                reference_kind text,direction text,account_kind text,currency text,basis_id int,amount bigint);
            CREATE TABLE settlement_bases(id int,model text,channel text,price_version text,
                selling_input bigint,selling_output bigint,cost_input bigint,cost_output bigint,
                cost_input_currency text,cost_output_currency text);
            CREATE TABLE relay_console_usage(account text,request text,input_tokens bigint,
                cached_input_tokens bigint,output_tokens bigint);
            CREATE TABLE relay_attempts(account text,request text,ordinal int,trace int,
                registered_ms bigint,channel text,local_binding jsonb,local_probe int);
            CREATE TABLE relay_attempt_responses(trace int,status int);
            INSERT INTO holds VALUES ('u_'||repeat('a',32),'bc_'||repeat('k',43),'settled',500000,'key');
            INSERT INTO entries SELECT 1,account,request,hold_key,'request','debit','held','usd',9,200000 FROM holds;
            INSERT INTO settlement_bases VALUES (9,'pilot','local','p1',100000000,200000000,80000000,160000000,'usd','usd');
            INSERT INTO relay_console_usage SELECT account,request,1000,0,500 FROM holds;
            INSERT INTO relay_attempts SELECT account,request,1,8,1,'local',
              '{"model":"pilot","identity":{"node":"N1","gpu":"G1","region":"R1","sha256":"hash","revision":3},
              "endpoint":"do-not-export","key_ref":"do-not-export"}',7 FROM holds;
            INSERT INTO relay_attempt_responses VALUES(8,200);
            INSERT INTO relay_attempts SELECT 'u_'||repeat('b',32),request,2,7,1,'other',NULL,NULL FROM holds;
        "#;
