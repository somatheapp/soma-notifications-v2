mod common;

#[tokio::test]
async fn test_mongodb_flow() {
    let _ctx = common::setup_clean_database();
}
