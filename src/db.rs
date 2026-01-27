use mongodb::{options::ClientOptions, Client, Database};

pub struct DatabaseContext {
    pub client: Client,
    pub database: Database,
}

impl DatabaseContext {
    pub async fn init() -> Result<Self, mongodb::error::Error> {
        let uri = env::var("MONGODB_URI").unwrap_or_else(|_| "mongodb://localhost:27017".into());

        let mut client_options = ClientOptions::parse(uri).await?;
        client_options.app_name = Some("notifications_v2".to_string());
        
        let client = Client::with_options(client_options)?;
        let database_name = client_options.default_database.clone().unwrap_or_else(|_| env::var("MONGODB_DB_NAME").unwrap_or_else(|| "soma".into()))?;
        let database = client.database(&database_name);

        Ok(Self { client, database})
    }
}
