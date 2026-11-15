use kernel::{
    error::DomainError,
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use testkit::{
    contracts::publication_repository::{
        PublicationRepositoryContractHarness, publication_repository_contract,
    },
    fakes::{
        audit_repository::FakeAuditRepository, change_repository::FakeChangeRepository,
        flag_repository::FakeFlagRepository, publication_repository::FakePublicationRepository,
        settings_repository::FakeSettingsRepository, store::FakeStore,
        unit_of_work::FakeUnitOfWork,
    },
};

struct Harness {
    uow: FakeUnitOfWork,
    repository: FakePublicationRepository,
    changes: FakeChangeRepository,
    settings: FakeSettingsRepository,
    flags: FakeFlagRepository,
    audits: FakeAuditRepository,
    foreign: FakeUnitOfWork,
}

#[async_trait::async_trait]
impl PublicationRepositoryContractHarness for Harness {
    type Uow = FakeUnitOfWork;
    type Repository = FakePublicationRepository;
    type Changes = FakeChangeRepository;
    type Settings = FakeSettingsRepository;
    type Flags = FakeFlagRepository;
    type Audits = FakeAuditRepository;

    fn uow(&self) -> &Self::Uow {
        &self.uow
    }

    fn repository(&self) -> &Self::Repository {
        &self.repository
    }

    fn changes(&self) -> &Self::Changes {
        &self.changes
    }

    fn settings(&self) -> &Self::Settings {
        &self.settings
    }

    fn flags(&self) -> &Self::Flags {
        &self.flags
    }

    fn audits(&self) -> &Self::Audits {
        &self.audits
    }

    async fn begin_foreign(&self) -> Result<TxHandle, DomainError> {
        self.foreign.begin(TransactionMode::ReadWrite).await
    }
}

#[tokio::test]
async fn publication_repository_fake_passes_contract() {
    let store = FakeStore::new();
    let harness = Harness {
        uow: FakeUnitOfWork::new(store.clone()),
        repository: FakePublicationRepository::new(store.clone()),
        changes: FakeChangeRepository::new(store.clone()),
        settings: FakeSettingsRepository::new(store.clone()),
        flags: FakeFlagRepository::new(store.clone()),
        audits: FakeAuditRepository::new(store),
        foreign: FakeUnitOfWork::new(FakeStore::new()),
    };
    publication_repository_contract(&harness).await;
}
